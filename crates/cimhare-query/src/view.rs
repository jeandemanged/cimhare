// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! A dataset as RDF triples, made while a query reads them.
//!
//! - The default graph has the triples of all instances in scope, each once. Each named graph has those of one
//!   model or file, see [`Graphs`]. For a query that names it, all of them have `rdfs:subClassOf` of
//!   the profile set: see [`hierarchy`](crate::hierarchy).
//! - Only what the profile set declares is found through the columns and referrers of the store. The rest is
//!   listed once, when a query first needs it: see [`Extra`].

use crate::focus::{FOCUS, Focus};
use crate::graphs::{Graphs, model, names};
use crate::hierarchy::HIERARCHY;
use crate::term::*;
use crate::wide::WIDE;
use crate::{Cell, Values};
use cimhare_meta::{AttrId, Class, ClassId, Datatype, Primitive, PropertyId};
use cimhare_store::{
    Compound, Dataset, Described, Fragment, Group, Instance, InstanceId, Object, ObjectId,
    Statement, StatementValue, Value,
};
use hashbrown::{HashMap, HashSet};
use spareval::{ExpressionTerm, InternalQuad, QueryableDataset};
use std::cell::{OnceCell, RefCell};
use std::convert::Infallible;
use std::rc::Rc;
use std::sync::Arc;

/// Base of the IRIs in a query, so that `<#_x>` can be written. Only for the parser: in the view, identifiers
/// that are not IRIs stay as they are.
pub(crate) const BASE: &str = "http://cimhare.invalid/#";
pub(crate) const MD: &str = "http://iec.ch/TC57/61970-552/ModelDescription/1#";
pub(crate) const DCAT: &str = "http://www.w3.org/ns/dcat#";
pub(crate) const DCT: &str = "http://purl.org/dc/terms/";
/// So many searches of one property by value, then its values are indexed.
const SCANS: u32 = 4;

pub(crate) type Triple<'d> = (Term<'d>, Term<'d>, Term<'d>);
pub(crate) type Triples<'d> = Box<dyn Iterator<Item = Triple<'d>> + 'd>;

/// Some instances, or all.
#[derive(Clone, Debug)]
pub(crate) struct Scope(Option<Rc<HashSet<InstanceId>>>);
impl Scope {
    fn has(&self, i: InstanceId) -> bool {
        self.0.as_ref().is_none_or(|s| s.contains(&i))
    }
    fn meets(&self, other: &Scope) -> bool {
        let mut all = other.0.iter().flat_map(|s| s.iter());
        self.0.is_none() || all.any(|i| self.has(*i))
    }
    /// The same for the same scope of one view.
    fn key(&self) -> usize {
        self.0.as_ref().map_or(0, |s| Rc::as_ptr(s) as usize)
    }
    pub fn of(ids: impl IntoIterator<Item = InstanceId>) -> Scope {
        Scope(Some(Rc::new(ids.into_iter().collect())))
    }
}

struct Graph<'d> {
    name: Term<'d>,
    scope: Scope,
}

/// Triples that the store has no quick way to: headers, values of compounds, and what the profile set
/// does not declare.
#[derive(Default)]
struct Extra<'d> {
    all: Vec<(Triple<'d>, InstanceId)>,
    by_subject: HashMap<Term<'d>, Vec<u32>>,
    by_predicate: HashMap<Term<'d>, Vec<u32>>,
    by_object: HashMap<Term<'d>, Vec<u32>>,
}
impl<'d> Extra<'d> {
    fn add(&mut self, t: Triple<'d>, instance: InstanceId) {
        let n = self.all.len() as u32;
        self.by_subject.entry(t.0.clone()).or_default().push(n);
        self.by_predicate.entry(t.1.clone()).or_default().push(n);
        self.by_object.entry(t.2.clone()).or_default().push(n);
        self.all.push((t, instance));
    }
    fn find(&self, w: &Wanted<'_, 'd>, scope: &Scope) -> Vec<Triple<'d>> {
        let keys = [
            w.s.map(|s| self.by_subject.get(s)),
            w.o.map(|o| self.by_object.get(o)),
            w.p.map(|p| self.by_predicate.get(p)),
        ];
        let shortest = keys
            .into_iter()
            .flatten()
            .map(|l| l.map_or(&[][..], Vec::as_slice))
            .min_by_key(|l| l.len());
        let fits = |(t, i): &&(Triple<'d>, InstanceId)| scope.has(*i) && w.fits(t);
        let found = |x: &(Triple<'d>, InstanceId)| x.0.clone();
        let mut out: Vec<_> = match shortest {
            Some(l) => {
                let all = l.iter().map(|n| &self.all[*n as usize]);
                all.filter(fits).map(found).collect()
            }
            None => self.all.iter().filter(fits).map(found).collect(),
        };
        once(&mut out);
        out
    }
}
/// Drops repeated triples.
fn once(all: &mut Vec<Triple<'_>>) {
    match all.len() {
        0 | 1 => {}
        2..16 => {
            let mut n = 1;
            while n < all.len() {
                if all[..n].contains(&all[n]) {
                    all.remove(n);
                } else {
                    n += 1;
                }
            }
        }
        _ => {
            let mut seen = HashSet::with_capacity(all.len());
            all.retain(|t| seen.insert(t.clone()));
        }
    }
}

/// What a query looks for. Absent parts can be anything.
#[derive(Clone, Copy)]
pub(crate) struct Wanted<'w, 'd> {
    pub s: Option<&'w Term<'d>>,
    pub p: Option<&'w Term<'d>>,
    pub o: Option<&'w Term<'d>>,
}
impl<'d> Wanted<'_, 'd> {
    fn fits(&self, t: &Triple<'d>) -> bool {
        self.s.is_none_or(|s| *s == t.0)
            && self.p.is_none_or(|p| *p == t.1)
            && self.o.is_none_or(|o| *o == t.2)
    }
}

type Terms<'d> = Rc<HashSet<Term<'d>>>;
type ByValue<'d> = Rc<HashMap<Term<'d>, Vec<ObjectId>>>;
enum Search<'d> {
    Count(u32),
    Index(ByValue<'d>),
}

struct Inner<'d> {
    ds: &'d Dataset,
    text: bool,
    default: Scope,
    graphs: Vec<Graph<'d>>,
    /// The place of the graph that an instance is in, if it is in one.
    graph_of: HashMap<InstanceId, usize>,
    /// Models by the key of their id.
    models: HashMap<String, u32>,
    /// Their ids.
    model_ids: Vec<&'d str>,
    /// Classes, properties, literals and models that are also objects: the Network Codes refer to properties.
    /// Their term is that of the object.
    objects_too: HashMap<Term<'d>, ObjectId>,
    /// The objects that are models.
    model_objects: HashSet<ObjectId>,
    /// Models that files refer to as objects, but none describes as one.
    models_too: HashMap<ObjectId, u32>,
    /// The other way: what an object is in the profile set.
    roles: HashMap<ObjectId, Term<'d>>,
    /// Groups by the term of their class.
    groups: HashMap<Term<'d>, Vec<Group<'d>>>,
    has_undeclared: bool,
    /// The same inside compounds.
    has_undeclared_inside: bool,
    headers: Extra<'d>,
    loose: OnceCell<Extra<'d>>,
    /// Values of enumerations that are objects or classes instead.
    strays: OnceCell<Extra<'d>>,
    /// What named graphs have of other scopes, by the key of these and the place of the graph. Kept, as these scopes
    /// have keys too.
    cuts: RefCell<HashMap<(usize, usize), Scope>>,
    /// Whether instances refer to an object, see [`View::refers`].
    referred: RefCell<HashMap<(usize, ObjectId), bool>>,
    /// See [`View::reach`].
    reaches: RefCell<HashMap<(usize, usize), Terms<'d>>>,
    /// By the instances they look in, see [`Scope::key`].
    searches: RefCell<HashMap<(usize, PropertyId), Search<'d>>>,
}

/// Cheap to clone.
#[derive(Clone)]
pub(crate) struct View<'d> {
    inner: Rc<Inner<'d>>,
    about: Option<Rc<About<'d>>>,
    /// Whether the classes are there when the evaluator asks for any property, under the name [`HIERARCHY`].
    hierarchy: bool,
}

/// Some instances, and what they refer to in others: of an object its classes, and of a model its header.
#[derive(Clone)]
pub(crate) struct Around {
    pub scope: Scope,
    /// Where the classes are looked up, with the scope.
    pub types: Scope,
    /// Where the headers are looked up, with the scope.
    pub all: Scope,
}
/// What the query of a shape sees.
pub(crate) struct About<'d> {
    pub around: Around,
    pub nodes: Option<Rc<Focus<'d>>>,
}

/// Whether a property is one of headers.
pub(crate) fn is_header(iri: &str) -> bool {
    [MD, DCAT, DCT].iter().any(|n| iri.starts_with(n))
}
/// The same for all spellings of a model id.
pub(crate) fn key(id: &str) -> &str {
    let id = id.strip_prefix("urn:uuid:").unwrap_or(id);
    let id = id.strip_prefix('#').unwrap_or(id);
    id.strip_prefix('_').unwrap_or(id)
}
fn iri(s: &str) -> oxrdf::Term {
    oxrdf::NamedNode::new_unchecked(s).into()
}

impl<'d> View<'d> {
    pub fn new(
        ds: &'d Dataset,
        instances: Option<&[InstanceId]>,
        values: Values,
        graphs: Graphs,
    ) -> View<'d> {
        let default = match instances {
            Some(i) => Scope::of(i.iter().copied()),
            None => Scope(None),
        };
        let mut inner = Inner {
            ds,
            text: values == Values::Text,
            default,
            graphs: vec![],
            graph_of: HashMap::new(),
            models: HashMap::new(),
            model_ids: vec![],
            objects_too: HashMap::new(),
            roles: HashMap::new(),
            model_objects: HashSet::new(),
            models_too: HashMap::new(),
            groups: HashMap::new(),
            has_undeclared: false,
            has_undeclared_inside: ds.has_undeclared_in_compounds(),
            headers: Extra::default(),
            loose: OnceCell::new(),
            strays: OnceCell::new(),
            cuts: RefCell::default(),
            referred: RefCell::default(),
            reaches: RefCell::default(),
            searches: RefCell::default(),
        };
        let of_profiles = ds.objects_of_profiles().into_iter().map(|(d, o)| {
            let t = match d {
                Described::Class(c) => Term::Class(c),
                Described::Property(p) => Term::Property(p),
                Described::Literal(l) => Term::Literal(l),
            };
            (t, o)
        });
        let others = [(Term::Type, TYPE), (Term::SubClassOf, SUB_CLASS_OF)];
        let others = others.into_iter();
        let others = others.filter_map(|(t, iri)| Some((t, ds.object(iri)?.id())));
        for (t, o) in of_profiles.chain(others) {
            inner.roles.insert(o, t.clone());
            inner.objects_too.insert(t, o);
        }
        let mut scopes: Vec<(Term<'d>, Vec<InstanceId>)> = vec![];
        let chosen = ds.instances().filter(|i| inner.default.has(i.id()));
        let chosen: Vec<Instance<'d>> = chosen.collect();
        // most models have ids
        let needs_files = graphs == Graphs::Files || chosen.iter().any(|i| model(*i).is_none());
        let files = if needs_files { names(ds) } else { vec![] };
        let file = |i: InstanceId| Term::Iri(files[i.index()].clone().into());
        // the graph of each model
        let mut of_models: Vec<usize> = vec![];
        for i in &chosen {
            let Some(id) = model(*i) else {
                scopes.push((file(i.id()), vec![i.id()]));
                continue;
            };
            if graphs == Graphs::Files {
                scopes.push((file(i.id()), vec![i.id()]));
            }
            let n = inner.model_ids.len() as u32;
            let known = *inner.models.entry(key(id).to_owned()).or_insert(n);
            if known < n {
                if graphs == Graphs::Models {
                    scopes[of_models[known as usize]].1.push(i.id());
                }
                continue;
            }
            let name = Term::Model(n);
            if let Some(o) = ds.object(id) {
                inner.objects_too.insert(name.clone(), o.id());
                inner.model_objects.insert(o.id());
                if !o.is_resolved() {
                    inner.models_too.insert(o.id(), n);
                }
            }
            if graphs == Graphs::Models {
                scopes.push((name, vec![i.id()]));
            }
            of_models.push(scopes.len() - 1);
            inner.model_ids.push(id);
        }
        for (name, ids) in scopes {
            let name = match name {
                // files can refer to it
                Term::Iri(name) => inner.intern_iri(&name),
                name => inner.canonical(name),
            };
            let scope = Scope::of(ids);
            inner.graphs.push(Graph { name, scope });
        }
        inner.number_graphs();
        for g in ds.groups() {
            let i = g.instance().id();
            inner.has_undeclared |= g.has_undeclared();
            if inner.default.has(i)
                && let Some(class) = inner.class_of(g)
            {
                inner.groups.entry(class).or_default().push(g);
            }
        }
        let mut headers = Extra::default();
        for i in chosen {
            inner.header(i, &mut headers);
        }
        inner.headers = headers;
        View {
            inner: Rc::new(inner),
            about: None,
            hierarchy: false,
        }
    }

    /// With more triples, as if an instance said them in its header.
    pub fn with_more(mut self, instance: InstanceId, more: &[oxrdf::Triple]) -> View<'d> {
        let term = |t: oxrdf::Term| self.intern(t);
        let all = more.iter().map(|t| {
            let (s, p) = (t.subject.clone().into(), t.predicate.clone().into());
            (term(s), term(p), term(t.object.clone()))
        });
        let all: Vec<_> = all.collect();
        if let Some(inner) = Rc::get_mut(&mut self.inner) {
            all.into_iter().for_each(|t| inner.headers.add(t, instance));
        }
        self
    }
    /// Only some instances, and the nodes that a query is about.
    pub fn about(&self, about: About<'d>) -> View<'d> {
        View {
            about: Some(Rc::new(about)),
            ..self.clone()
        }
    }
    /// For a query with a path along the classes.
    pub fn with_hierarchy(self, hierarchy: bool) -> View<'d> {
        View { hierarchy, ..self }
    }
    /// Whether a file says nothing at all.
    pub fn has_empty_graph(&self) -> bool {
        let inner = &*self.inner;
        let full: HashSet<usize> = inner
            .ds
            .groups()
            .map(|g| g.instance().id())
            .chain(inner.headers.all.iter().map(|t| t.1))
            .filter_map(|i| inner.graph_of.get(&i).copied())
            .collect();
        full.len() < inner.graphs.len()
    }
    /// Whether a term is the model of an instance.
    pub fn is_model(&self, t: &Term<'d>) -> bool {
        match t {
            Term::Model(_) => true,
            Term::Object(o) => self.inner.model_objects.contains(o),
            _ => false,
        }
    }
    /// The named graphs, with what they have of the scope.
    fn graphs(&self, name: Option<&Term<'d>>) -> Vec<(Term<'d>, Scope)> {
        let all = self.inner.graphs.iter().enumerate();
        self.within(all.filter(|(_, g)| name.is_none_or(|x| *x == g.name)))
    }
    /// Those that can have what a query looks for. A dataset can have a hundred files, and few of them say something of
    /// an object.
    fn graphs_with(&self, w: &Wanted<'_, 'd>) -> Vec<(Term<'d>, Scope)> {
        let inner = &*self.inner;
        let of = |x: Object<'d>, all: &mut Vec<usize>| {
            let instances = x.fragments().map(|f| f.instance().id());
            all.extend(instances.filter_map(|i| inner.graph_of.get(&i)));
        };
        // without what is said elsewhere than in the object
        let is_plain = |t: &Term<'d>, o: ObjectId, headers: &HashMap<Term<'d>, Vec<u32>>| {
            !inner.roles.contains_key(&o) && !headers.contains_key(t)
        };
        let mut only = vec![];
        match (w.s, w.p.map(|p| inner.role(p)), w.o) {
            (Some(s @ Term::Object(o)), ..) if is_plain(s, *o, &inner.headers.by_subject) => {
                of(inner.ds.object_by_id(*o), &mut only);
            }
            (None, Some(Term::Property(PropertyId::End(e))), Some(t @ Term::Object(o)))
                if !inner.has_loose() && is_plain(t, *o, &inner.headers.by_object) =>
            {
                let from = inner.ds.object_by_id(*o).referrers();
                from.filter(|r| r.0 == e).for_each(|r| of(r.1, &mut only));
            }
            _ => return self.graphs(None),
        }
        only.sort_unstable();
        only.dedup();
        self.within(only.into_iter().map(|n| (n, &inner.graphs[n])))
    }
    fn within<'g>(
        &self,
        graphs: impl Iterator<Item = (usize, &'g Graph<'d>)>,
    ) -> Vec<(Term<'d>, Scope)>
    where
        'd: 'g,
    {
        let mut out = vec![];
        for (n, g) in graphs {
            let scope = match &self.about {
                Some(a) if !a.around.scope.meets(&g.scope) => continue,
                Some(a) => self.cut(&a.around.scope, n, &g.scope),
                None => g.scope.clone(),
            };
            out.push((g.name.clone(), scope));
        }
        out
    }
    fn cut(&self, scope: &Scope, graph: usize, of: &Scope) -> Scope {
        let ids = || of.0.iter().flat_map(|s| s.iter().copied());
        if ids().all(|i| scope.has(i)) {
            return of.clone();
        }
        let mut cuts = self.inner.cuts.borrow_mut();
        let cut = cuts.entry((scope.key(), graph));
        cut.or_insert_with(|| Scope::of(ids().filter(|i| scope.has(*i))))
            .clone()
    }
    /// The triples of some instances, and what they refer to in others. Each once.
    pub fn find_around(&self, w: Wanted<'_, 'd>, a: &Around, classes: bool) -> Triples<'d> {
        let own = self.find(w, &a.scope, classes);
        let more = self.around(w, a);
        match more.is_empty() {
            true => own,
            false => Box::new(own.chain(more)),
        }
    }
    /// Those of others.
    fn around(&self, w: Wanted<'_, 'd>, a: &Around) -> Vec<Triple<'d>> {
        let inner = &*self.inner;
        let mut out = vec![];
        let own = |t: &Triple<'d>| {
            let w = Wanted {
                s: Some(&t.0),
                p: Some(&t.1),
                o: Some(&t.2),
            };
            self.find(w, &a.scope, true).next().is_some()
        };
        let kind = inner.canonical(Term::Type);
        if a.types.key() != a.scope.key()
            && w.p.is_none_or(|p| *p == kind)
            && w.s.is_none_or(|s| matches!(s, Term::Object(_)))
        {
            let p = Some(&kind);
            let all = self.find(Wanted { p, ..w }, &a.types, false);
            out.extend(all.filter(|t| !own(t) && self.is_around(&t.0, a)));
        }
        if a.all.key() != a.scope.key() && w.s.is_none_or(|s| self.is_in_header(s)) {
            let all = inner.headers.find(&w, &a.all).into_iter();
            out.extend(all.filter(|t| !own(t) && self.reach(a).contains(&t.0)));
        }
        once(&mut out);
        out
    }
    /// The values of a property of a node, as [`View::find_around`] has them.
    pub fn values_around(&self, s: &Term<'d>, p: &Term<'d>, a: &Around) -> Vec<Term<'d>> {
        let values = |scope: &Scope| {
            self.declared_values(s, p, scope).unwrap_or_else(|| {
                let w = Wanted {
                    s: Some(s),
                    p: Some(p),
                    o: None,
                };
                self.find(w, scope, true).map(|t| t.2).collect()
            })
        };
        let mut out = values(&a.scope);
        // most are neither, or the other files say nothing more
        let is_type = || *p == self.inner.canonical(Term::Type);
        let more = self.is_in_header(s)
            || a.types.key() != a.scope.key() && is_type() && values(&a.types).len() > out.len();
        if more {
            let w = Wanted {
                s: Some(s),
                p: Some(p),
                o: None,
            };
            out.extend(self.around(w, a).into_iter().map(|t| t.2));
        }
        out
    }
    /// Whether a node is a model, or something inside a header.
    fn is_in_header(&self, t: &Term<'d>) -> bool {
        self.is_model(t) || matches!(t, Term::Blank(b) if matches!(b.root, Root::Header(_)))
    }
    /// Whether instances refer to an object, or the header of a model does to which they refer.
    fn is_around(&self, t: &Term<'d>, a: &Around) -> bool {
        matches!(t, Term::Object(o) if self.refers(*o, &a.scope)) || self.reach(a).contains(t)
    }
    /// Whether an object is a value of something that instances say, but for headers.
    fn refers(&self, o: ObjectId, scope: &Scope) -> bool {
        let inner = &*self.inner;
        let at = (scope.key(), o);
        if let Some(known) = inner.referred.borrow().get(&at) {
            return *known;
        }
        let in_extra = |e: &Extra<'d>| {
            let all = e.by_object.get(&Term::Object(o));
            let mut all = all.into_iter().flatten();
            all.any(|n| scope.has(e.all[*n as usize].1))
        };
        let mut from = inner.ds.object_by_id(o).referrers();
        let found = from.any(|(e, from)| inner.refers(from, e, o, scope))
            || inner.has_loose() && in_extra(self.loose())
            || in_extra(self.strays());
        inner.referred.borrow_mut().insert(at, found);
        found
    }
    /// What the headers of some instances refer to, and the models to which their objects refer, with what the headers
    /// of these refer to in turn.
    fn reach(&self, a: &Around) -> Terms<'d> {
        let inner = &*self.inner;
        let at = (a.scope.key(), a.all.key());
        if let Some(known) = inner.reaches.borrow().get(&at) {
            return known.clone();
        }
        let own = |e: &Extra<'d>| -> Vec<Term<'d>> {
            let all = e.all.iter().filter(|t| a.scope.has(t.1));
            all.map(|t| t.0.2.clone()).collect()
        };
        let mut open = own(&inner.headers);
        if inner.has_loose() {
            open.extend(own(self.loose()).into_iter().filter(|t| self.is_model(t)));
        }
        let models = inner.model_objects.iter();
        let models = models.filter(|o| self.refers(**o, &a.scope));
        open.extend(models.map(|o| Term::Object(*o)));
        let mut seen = HashSet::new();
        while let Some(t) = open.pop() {
            if !(matches!(t, Term::Object(_)) || self.is_in_header(&t)) || !seen.insert(t.clone()) {
                continue;
            }
            let all = inner.headers.by_subject.get(&t).into_iter().flatten();
            let all = all.map(|n| &inner.headers.all[*n as usize]);
            open.extend(all.filter(|t| a.all.has(t.1)).map(|t| t.0.2.clone()));
        }
        let seen = Rc::new(seen);
        inner.reaches.borrow_mut().insert(at, seen.clone());
        seen
    }
    pub fn dataset(&self) -> &'d Dataset {
        self.inner.ds
    }
    pub fn set(&self) -> &'d cimhare_meta::ProfileSet {
        self.inner.ds.profile_set()
    }

    /// Only these models: those of the default graph, and the named graphs. `Err` has the first one that is
    /// not there.
    pub fn restrict(
        &mut self,
        default: &[oxrdf::NamedNode],
        named: &[oxrdf::NamedNode],
    ) -> Result<(), String> {
        let find = |n: &oxrdf::NamedNode| {
            let term = self.inner.intern_iri(n.as_str());
            let at = self.inner.graphs.iter().position(|g| g.name == term);
            at.ok_or_else(|| n.as_str().to_owned())
        };
        let default: Vec<_> = default.iter().map(find).collect::<Result<_, _>>()?;
        let named: Vec<_> = named.iter().map(find).collect::<Result<_, _>>()?;
        if let Some(inner) = Rc::get_mut(&mut self.inner) {
            let of = |g: &usize| inner.graphs[*g].scope.0.iter().flat_map(|s| s.iter());
            inner.default = Scope::of(default.iter().flat_map(of).copied());
            let keep: HashSet<usize> = named.into_iter().collect();
            let mut at = 0..;
            inner
                .graphs
                .retain(|_| at.next().is_some_and(|n| keep.contains(&n)));
            inner.number_graphs();
        }
        Ok(())
    }

    pub fn intern(&self, t: oxrdf::Term) -> Term<'d> {
        let inner = &*self.inner;
        match t {
            oxrdf::Term::NamedNode(n) => inner.intern_iri(n.as_str()),
            oxrdf::Term::BlankNode(b) => match Blank::from_label(b.as_str()) {
                Some(b) => Term::Blank(b),
                None => Term::Other(Arc::new(b.into())),
            },
            oxrdf::Term::Literal(l) => {
                let (text, datatype, language) = l.destruct();
                match (language, datatype) {
                    (Some(l), _) => Term::Lang(text.into(), Language(l.into())),
                    (None, Some(d)) => Term::typed(text.into(), d.as_str()),
                    (None, None) => Term::Text(text.into(), Primitive::String),
                }
            }
        }
    }
    /// Also the way to the evaluator, which compares language tags as they are: `languages` changes them.
    fn term_with(&self, t: &Term<'d>, languages: fn(&str) -> String) -> oxrdf::Term {
        let ds = self.inner.ds;
        let set = ds.profile_set();
        let literal = |text: &str, p: Primitive| -> oxrdf::Term {
            let datatype = oxrdf::NamedNode::new_unchecked(format!("{XSD}{}", xsd(p)));
            oxrdf::Literal::new_typed_literal(text, datatype).into()
        };
        match t {
            Term::Object(o) => iri(&self.object_iri(*o)),
            Term::Model(n) => iri(self.inner.model_ids[*n as usize]),
            Term::Type => iri(TYPE),
            Term::SubClassOf => iri(SUB_CLASS_OF),
            Term::Class(c) => iri(set.class(*c).iri()),
            Term::Property(PropertyId::Attribute(a)) => iri(set.attribute(*a).iri()),
            Term::Property(PropertyId::End(e)) => iri(set.end(*e).iri()),
            Term::Literal(l) => iri(set.literal(*l).iri()),
            Term::Iri(i) => iri(i),
            Term::Blank(b) => oxrdf::BlankNode::new_unchecked(b.label()).into(),
            Term::Float(x) => literal(&number(x.0), Primitive::Float),
            Term::Decimal(x) => literal(&x.text(), Primitive::Decimal),
            Term::Integer(i) => literal(&i.to_string(), Primitive::Integer),
            Term::Boolean(b) => literal(&b.to_string(), Primitive::Boolean),
            Term::DateTime(t) => literal(&t.text, Primitive::DateTime),
            Term::Text(t, Primitive::String) => {
                oxrdf::Literal::new_simple_literal(t.to_string()).into()
            }
            Term::Text(t, p) => literal(t, *p),
            Term::Lang(t, l) => oxrdf::Literal::new_language_tagged_literal_unchecked(
                t.to_string(),
                languages(&l.0),
            )
            .into(),
            Term::Other(t) => (**t).clone(),
        }
    }
    pub fn term(&self, t: &Term<'d>) -> oxrdf::Term {
        self.term_with(t, str::to_owned)
    }
    /// A model has the IRI of its header, not the spelling of a reference.
    fn object_iri(&self, o: ObjectId) -> String {
        match self.inner.models_too.get(&o) {
            Some(m) => self.inner.model_ids[*m as usize].to_owned(),
            None => self.inner.ds.object_by_id(o).iri(),
        }
    }
    /// The value for a result.
    pub fn cell(&self, t: oxrdf::Term) -> Cell {
        let t = self.intern(t);
        match &t {
            Term::Object(o) => match self.inner.roles.get(o) {
                // files also refer to it, as to an object
                Some(Term::Literal(l)) => Cell::Literal(*l),
                role => {
                    let other = role.is_some() || self.inner.models_too.contains_key(o);
                    match other && !self.inner.ds.object_by_id(*o).is_resolved() {
                        true => Cell::Iri(self.object_iri(*o)),
                        false => Cell::Object(*o),
                    }
                }
            },
            Term::Literal(l) => Cell::Literal(*l),
            Term::Float(x) => Cell::Float(x.0),
            Term::Decimal(x) => Cell::Float(x.value()),
            Term::Integer(i) => Cell::Integer(*i),
            Term::Boolean(b) => Cell::Boolean(*b),
            Term::Text(t, _) => Cell::Text(t.to_string()),
            Term::DateTime(t) => Cell::Text(t.text.to_string()),
            Term::Lang(text, language) => Cell::LangText {
                text: text.to_string(),
                language: language.0.to_string(),
            },
            t => match self.term(t) {
                oxrdf::Term::NamedNode(n) => Cell::Iri(n.into_string()),
                oxrdf::Term::BlankNode(b) => Cell::Blank(b.into_string()),
                oxrdf::Term::Literal(l) => Cell::Text(l.value().to_owned()),
            },
        }
    }
    /// The IRI of the same thing as the view gives it.
    pub fn canonical_iri(&self, n: &str) -> Option<oxrdf::NamedNode> {
        match self.term(&self.inner.intern_iri(n)) {
            oxrdf::Term::NamedNode(n) => Some(n),
            _ => None,
        }
    }

    // --- what is there, for warnings

    /// Whether a triple can have this predicate.
    pub fn knows_property(&self, iri: &str) -> bool {
        let inner = &*self.inner;
        let t = inner.intern_iri(iri);
        match inner.role(&t) {
            Term::Property(_) | Term::Type | Term::SubClassOf => true,
            _ => {
                inner.headers.by_predicate.contains_key(&t)
                    || [MD, DCAT, DCT].iter().any(|n| iri.starts_with(n))
                    || inner.has_loose() && self.loose().by_predicate.contains_key(&t)
            }
        }
    }
    pub fn knows_class(&self, iri: &str) -> bool {
        let inner = &*self.inner;
        let t = inner.intern_iri(iri);
        matches!(inner.role(&t), Term::Class(_))
            || inner.groups.contains_key(&t)
            || inner.headers.by_object.contains_key(&t)
            || [MD, DCAT].iter().any(|n| iri.starts_with(n))
            || inner.has_loose() && self.loose().by_object.contains_key(&t)
    }
    /// Whether no object has exactly this class, but some have a subclass of it.
    pub fn has_only_subclasses(&self, iri: &str) -> bool {
        let Term::Class(c) = self.inner.role(&self.inner.intern_iri(iri)) else {
            return false;
        };
        let has = |c: Class<'_>| self.inner.groups.contains_key(&self.inner.class(c.id()));
        let class = self.inner.ds.profile_set().class(c);
        !has(class) && class.descendants().any(has)
    }

    // --- triples

    fn loose(&self) -> &Extra<'d> {
        self.inner.loose.get_or_init(|| self.inner.find_loose())
    }

    fn strays(&self) -> &Extra<'d> {
        self.inner.strays.get_or_init(|| self.inner.find_strays())
    }

    /// The class and its subclasses; any other term alone.
    pub fn with_subclasses(&self, class: &Term<'d>) -> Vec<Term<'d>> {
        let mut all = vec![class.clone()];
        if let Term::Class(c) = self.inner.role(class) {
            let below = self.inner.ds.profile_set().class(c).descendants();
            all.extend(below.map(|c| self.inner.class(c.id())));
        }
        all
    }
    /// Whether a class is another one or a subclass of it.
    pub fn is_subclass(&self, class: &Term<'d>, of: &Term<'d>) -> bool {
        class == of
            || match (self.inner.role(class), self.inner.role(of)) {
                (Term::Class(c), Term::Class(d)) => self.inner.ds.profile_set().class(c).is_a(d),
                _ => false,
            }
    }
    /// The values of a property of an object, each once, without building triples. `None` if there can be others
    /// than those of the columns.
    pub fn declared_values(
        &self,
        s: &Term<'d>,
        p: &Term<'d>,
        scope: &Scope,
    ) -> Option<Vec<Term<'d>>> {
        let inner = &*self.inner;
        let (Term::Object(o), false, true) =
            (s, inner.has_undeclared, inner.objects_too.is_empty())
        else {
            return None;
        };
        let mut out: Vec<Term<'d>> = vec![];
        for f in inner.ds.object_by_id(*o).fragments() {
            if !scope.has(f.instance().id()) {
                continue;
            }
            match p {
                Term::Property(q) => out.extend(inner.values(f, *q)),
                Term::Type => out.extend(inner.class_of_fragment(f)),
                Term::SubClassOf => return None,
                _ => {}
            }
        }
        if out.len() > 1 {
            let mut seen = HashSet::with_capacity(out.len());
            out.retain(|t| seen.insert(t.clone()));
        }
        Some(out)
    }

    /// `classes`: with `rdfs:subClassOf` of the profile set.
    pub fn find(&self, w: Wanted<'_, 'd>, scope: &Scope, classes: bool) -> Triples<'d> {
        let inner = &self.inner;
        let mut out = vec![];
        if classes {
            // also in the graph of a file: a path only starts at terms of its graph
            inner.schema(&w, &mut out);
        }
        match (w.s, w.p, w.o) {
            (Some(Term::Object(o)), ..) => {
                inner.of_object(inner.ds.object_by_id(*o), &w, scope, &mut out);
            }
            (Some(Term::Blank(b)), ..) => out.extend(match b.root {
                Root::Header(_) => inner.headers.find(&w, scope),
                _ => self.loose().find(&w, scope),
            }),
            (Some(_), ..) => out.extend(inner.headers.find(&w, scope)),
            (None, Some(p), _) => return Box::new(self.of_property(p, w, scope, out)),
            (None, None, Some(target @ Term::Object(o))) => {
                let to = inner.ds.object_by_id(*o);
                for (e, from) in to.referrers() {
                    if inner.refers(from, e, *o, scope) {
                        let p = inner.property(PropertyId::End(e));
                        out.push((Term::Object(from.id()), p, target.clone()));
                    }
                }
                out.extend(inner.headers.find(&w, scope));
                out.extend(self.loose().find(&w, scope));
                if inner.roles.contains_key(o) {
                    // also the class or the literal of something
                    out.extend(self.objects(Some(target.clone()), scope));
                } else {
                    out.extend(self.strays().find(&w, scope));
                }
                once(&mut out);
            }
            // of a path such as `a/rdfs:subClassOf*`, for each graph
            (None, None, Some(Term::Class(_))) => {
                let declared = |t: &Triple<'d>| inner.is_declared(t, scope);
                let loose = self.loose().find(&w, scope).into_iter();
                out.extend(loose.filter(|t| !declared(t)));
                out.extend(self.strays().find(&w, scope));
                let p = inner.canonical(Term::Type);
                // with the headers
                out.extend(inner.headers.find(&w, scope));
                let w = Wanted { p: Some(&p), ..w };
                return Box::new(self.of_property(&p, w, scope, out));
            }
            (None, None, o) => {
                let all: Triples<'d> = match o {
                    Some(o) => Box::new(self.objects(Some(o.clone()), scope)),
                    None => Box::new(self.objects(None, scope)),
                };
                let extra = [&inner.headers, self.loose()].into_iter();
                // those of objects are in `all`
                let of_object = |t: &Triple<'d>| match t.0 {
                    Term::Object(o) => inner.ds.object_by_id(o).is_resolved(),
                    _ => false,
                };
                let extra = extra.flat_map(|e| e.find(&w, scope));
                out.extend(extra.filter(|t| !of_object(t)));
                once(&mut out);
                return Box::new(out.into_iter().chain(all));
            }
        }
        once(&mut out);
        Box::new(out.into_iter())
    }
    /// Triples of all objects; `o` is the object of the triple.
    fn objects(
        &self,
        o: Option<Term<'d>>,
        scope: &Scope,
    ) -> impl Iterator<Item = Triple<'d>> + use<'d> {
        let (view, scope) = (self.clone(), scope.clone());
        self.inner.ds.objects().flat_map(move |x| {
            let w = Wanted {
                s: None,
                p: None,
                o: o.as_ref(),
            };
            let mut out = vec![];
            view.inner.of_object(x, &w, &scope, &mut out);
            once(&mut out);
            out
        })
    }

    /// Triples with this property, from any subject. `first` are others that are part of the result.
    fn of_property(
        &self,
        p: &Term<'d>,
        w: Wanted<'_, 'd>,
        scope: &Scope,
        first: Vec<Triple<'d>>,
    ) -> Triples<'d> {
        let inner = &self.inner;
        let mut out = first;
        out.extend(inner.headers.find(&w, scope));
        let set = inner.ds.profile_set();
        let role = inner.role(p);
        let class = w.o.map(|o| inner.role(o));
        let of_compound = match (&role, &class) {
            (Term::Type, Some(Term::Class(c))) => set.class(*c).is_compound(),
            (Term::Type, None) => true,
            (Term::Property(PropertyId::Attribute(a)), _) => {
                set.attribute(*a).declaring_class().is_compound()
            }
            _ => false,
        };
        if inner.has_loose() || of_compound {
            let same = |t: &Triple<'d>| inner.is_declared(t, scope);
            let loose = self.loose().find(&w, scope);
            out.extend(loose.into_iter().filter(|t| !same(t)));
        }
        once(&mut out);
        let out = out.into_iter();
        let ds = inner.ds;
        match (&role, w.o) {
            (Term::Type, class) => {
                let p = p.clone();
                let groups: Vec<Group<'d>> = match class {
                    Some(c) => inner.groups.get(c).cloned().unwrap_or_default(),
                    None => {
                        let mut all: Vec<_> = inner.groups.values().flatten().copied().collect();
                        // the same order each time
                        all.sort_by_cached_key(|g| {
                            let first = g.fragments().next().map(|f| f.object().id());
                            (g.instance().id(), first)
                        });
                        all
                    }
                };
                let inside = scope.clone();
                let groups = groups.into_iter();
                let groups = groups.filter(move |g| inside.has(g.instance().id()));
                let (view, scope) = (self.clone(), scope.clone());
                Box::new(out.chain(groups.flat_map(move |g| {
                    let class = view.inner.class_of(g);
                    let (view, scope, p) = (view.clone(), scope.clone(), p.clone());
                    g.fragments().filter_map(move |f| {
                        let class = class.clone()?;
                        let said = |f: Fragment<'d>| view.inner.class_of_fragment(f);
                        let mut before = view.inner.before(f, &scope);
                        let known = before.any(|b| said(b).as_ref() == Some(&class));
                        (!known).then(|| (Term::Object(f.object().id()), p.clone(), class))
                    })
                })))
            }
            (Term::Property(PropertyId::End(e)), Some(target)) => {
                let Term::Object(o) = target else {
                    return Box::new(out);
                };
                let (view, scope, e, o) = (self.clone(), scope.clone(), *e, *o);
                let from = ds.object_by_id(o).referrers();
                let from = from.filter(move |r| r.0 == e && view.inner.refers(r.1, e, o, &scope));
                let p = p.clone();
                Box::new(out.chain(
                    from.map(move |(_, r)| (Term::Object(r.id()), p.clone(), Term::Object(o))),
                ))
            }
            (Term::Property(q), None) => Box::new(out.chain(self.column(*q, scope))),
            (Term::Property(q), Some(value)) => {
                if let Some(index) = self.search(*q, scope) {
                    let found = index.get(value).cloned().unwrap_or_default();
                    let (p, value) = (p.clone(), value.clone());
                    let found = found.into_iter().map(Term::Object);
                    return Box::new(out.chain(found.map(move |s| (s, p.clone(), value.clone()))));
                }
                let value = value.clone();
                Box::new(out.chain(self.column(*q, scope).filter(move |t| t.2 == value)))
            }
            _ => Box::new(out),
        }
    }
    /// All values of a declared property of objects, each triple once.
    fn column(&self, q: PropertyId, scope: &Scope) -> impl Iterator<Item = Triple<'d>> + use<'d> {
        let (view, scope) = (self.clone(), scope.clone());
        let groups = self.inner.ds.groups();
        let (inside, p) = (scope.clone(), self.inner.property(q));
        let groups =
            groups.filter(move |g| inside.has(g.instance().id()) && g.properties().any(|x| x == q));
        groups.flat_map(Group::fragments).flat_map(move |f| {
            let mut values = view.inner.values(f, q);
            let single = values.len() <= 1;
            for b in view.inner.before(f, &scope) {
                let known = view.inner.values(b, q);
                values.retain(|v| !known.contains(v));
            }
            if !single {
                let mut seen = HashSet::new();
                values.retain(|v| seen.insert(v.clone()));
            }
            let (s, p) = (Term::Object(f.object().id()), p.clone());
            values
                .into_iter()
                .map(move |v| (s.clone(), p.clone(), v))
                .collect::<Vec<_>>()
        })
    }
    /// Objects by the value of a property, once it was searched a few times.
    fn search(&self, q: PropertyId, scope: &Scope) -> Option<ByValue<'d>> {
        let mut searches = self.inner.searches.borrow_mut();
        let s = searches.entry((scope.key(), q)).or_insert(Search::Count(0));
        match s {
            Search::Index(i) => return Some(i.clone()),
            Search::Count(n) if *n < SCANS => {
                *n += 1;
                return None;
            }
            Search::Count(_) => {}
        }
        let mut index: HashMap<Term<'d>, Vec<ObjectId>> = HashMap::new();
        for (s, _, v) in self.column(q, scope) {
            if let Term::Object(s) = s {
                index.entry(v).or_default().push(s);
            }
        }
        let index = Rc::new(index);
        *s = Search::Index(index.clone());
        Some(index)
    }
}

/// The model of an instance without an id.
fn nameless<'d>(i: Instance<'d>) -> Term<'d> {
    Term::Blank(Blank {
        root: Root::Header(i.id().index() as u32),
        path: [].into(),
    })
}

impl<'d> Inner<'d> {
    fn number_graphs(&mut self) {
        let all = self.graphs.iter().enumerate();
        let all = all.flat_map(|(n, g)| {
            g.scope
                .0
                .iter()
                .flat_map(move |s| s.iter().map(move |i| (*i, n)))
        });
        self.graph_of = all.collect();
    }
    /// The object with the IRI of this term if there is one, otherwise the term.
    fn canonical(&self, t: Term<'d>) -> Term<'d> {
        if self.objects_too.is_empty() {
            return t;
        }
        self.objects_too.get(&t).map_or(t, |o| Term::Object(*o))
    }
    /// Whether [`View::loose`] can have more than the values of compounds.
    fn has_loose(&self) -> bool {
        self.has_undeclared || self.has_undeclared_inside
    }
    /// What the term is in the profile set, if it is something there.
    fn role(&self, t: &Term<'d>) -> Term<'d> {
        let role = match t {
            Term::Object(o) => self.roles.get(o),
            _ => None,
        };
        role.unwrap_or(t).clone()
    }
    fn class(&self, c: ClassId) -> Term<'d> {
        self.canonical(Term::Class(c))
    }
    fn property(&self, p: PropertyId) -> Term<'d> {
        self.canonical(Term::Property(p))
    }
    fn class_iri(&self, class: Option<Class<'d>>, iri: &'d str) -> Option<Term<'d>> {
        match class {
            Some(c) => Some(self.class(c.id())),
            None => (!iri.is_empty()).then(|| self.intern_text(iri)),
        }
    }
    fn class_of(&self, g: Group<'d>) -> Option<Term<'d>> {
        self.class_iri(g.class(), g.class_iri())
    }
    fn class_of_fragment(&self, f: Fragment<'d>) -> Option<Term<'d>> {
        self.class_iri(f.class(), f.class_iri())
    }
    /// `None` for an IRI that nothing in the dataset has.
    fn known_iri(&self, s: &str) -> Option<Term<'d>> {
        let id = s.strip_prefix(BASE).unwrap_or(s);
        if let Some(o) = self.ds.object(id) {
            return Some(Term::Object(o.id()));
        }
        if let Some(m) = self.models.get(key(id)) {
            return Some(Term::Model(*m));
        }
        let set = self.ds.profile_set();
        Some(match s {
            TYPE => Term::Type,
            SUB_CLASS_OF => Term::SubClassOf,
            _ => {
                if let Some(c) = set.class_by_iri(s) {
                    Term::Class(c.id())
                } else if let Some(p) = set.property_by_iri(s) {
                    Term::Property(p)
                } else {
                    Term::Literal(set.literal_by_iri(s)?.id())
                }
            }
        })
    }
    fn intern_iri(&self, s: &str) -> Term<'d> {
        let known = self.known_iri(s);
        let s = s.strip_prefix(BASE).unwrap_or(s);
        known.unwrap_or_else(|| Term::Iri(s.to_owned().into()))
    }
    /// The same without a copy.
    fn intern_text(&self, s: &'d str) -> Term<'d> {
        self.known_iri(s).unwrap_or(Term::Iri(Str::Ref(s)))
    }

    /// The value as a term.
    fn value(&self, v: Value<'d>, datatype: Datatype) -> Term<'d> {
        let primitive = match datatype {
            Datatype::Primitive(p) => p,
            _ => Primitive::String,
        };
        let text = |s: String| Term::Text(s.into(), Primitive::String);
        match v {
            // as `text_of`
            Value::Float(x) if self.text => text(number(x)),
            Value::Float(x) => match Decimal::new(x).filter(|_| primitive == Primitive::Decimal) {
                Some(d) => Term::Decimal(d),
                None => Term::Float(Float(x)),
            },
            Value::Integer(i) if self.text => text(i.to_string()),
            Value::Integer(i) => Term::Integer(i),
            Value::Boolean(b) if self.text => text(b.to_string()),
            Value::Boolean(b) => Term::Boolean(b),
            Value::Literal(l) => self.canonical(Term::Literal(l)),
            Value::LangText { text, language } => {
                Term::Lang(Str::Ref(text), Language(Str::Ref(language)))
            }
            Value::Compound(c) => Term::Blank(compound(c)),
            Value::Invalid(s) if matches!(datatype, Datatype::Enumeration(_)) => {
                self.intern_text(s)
            }
            Value::Text(s) | Value::Invalid(s) if self.text => {
                Term::Text(Str::Ref(s), Primitive::String)
            }
            Value::Text(s) | Value::Invalid(s) => Term::literal(Str::Ref(s), primitive),
            // a new kind of value, which this crate would have to learn first
            v => text(format!("{v:?}")),
        }
    }
    /// What one instance says of one property of an object, as declared.
    fn values(&self, f: Fragment<'d>, q: PropertyId) -> Vec<Term<'d>> {
        match q {
            PropertyId::Attribute(a) => {
                let datatype = self.ds.profile_set().attribute(a).datatype();
                f.values_of(a).map(|v| self.value(v, datatype)).collect()
            }
            PropertyId::End(e) => f.references_of(e).map(Term::Object).collect(),
        }
    }
    /// Fragments of the same object that come before this one.
    fn before(
        &self,
        f: Fragment<'d>,
        scope: &Scope,
    ) -> impl Iterator<Item = Fragment<'d>> + use<'d> {
        let (at, scope) = (f.position(), scope.clone());
        let all = f.object().fragments();
        all.take_while(move |x| x.position() != at)
            .filter(move |x| scope.has(x.instance().id()))
    }
    /// Whether an instance in scope writes this reference.
    fn refers(
        &self,
        from: Object<'d>,
        e: cimhare_meta::EndId,
        to: ObjectId,
        scope: &Scope,
    ) -> bool {
        scope.0.is_none()
            || from
                .fragments()
                .filter(|f| scope.has(f.instance().id()))
                .any(|f| f.references_of(e).any(|o| o == to))
    }
    /// Whether the columns have the triple too.
    fn is_declared(&self, t: &Triple<'d>, scope: &Scope) -> bool {
        let Term::Object(o) = t.0 else { return false };
        let mut said = self.ds.object_by_id(o).fragments();
        said.any(|f| {
            scope.has(f.instance().id())
                && match self.role(&t.1) {
                    Term::Type => self.class_of_fragment(f).as_ref() == Some(&t.2),
                    Term::Property(q) => self.values(f, q).contains(&t.2),
                    _ => false,
                }
        })
    }

    /// Triples of one object, possibly repeated.
    fn of_object(
        &self,
        x: Object<'d>,
        w: &Wanted<'_, 'd>,
        scope: &Scope,
        out: &mut Vec<Triple<'d>>,
    ) {
        let s = Term::Object(x.id());
        let fits = |o: &Term<'d>| w.o.is_none_or(|x| x == o);
        let role = w.p.map(|p| self.role(p));
        for f in x.fragments().filter(|f| scope.has(f.instance().id())) {
            if role.as_ref().is_none_or(|p| *p == Term::Type)
                && let Some(c) = self.class_of_fragment(f).filter(fits)
            {
                out.push((s.clone(), self.canonical(Term::Type), c));
            }
            match &role {
                None => {
                    let set = self.ds.profile_set();
                    for (a, v) in f.attributes() {
                        let v = self.value(v, set.attribute(a).datatype());
                        if fits(&v) {
                            let p = self.property(PropertyId::Attribute(a));
                            out.push((s.clone(), p, v));
                        }
                    }
                    for (e, o) in f.references() {
                        let o = Term::Object(o);
                        if fits(&o) {
                            out.push((s.clone(), self.property(PropertyId::End(e)), o));
                        }
                    }
                }
                Some(Term::Property(q)) => {
                    let p = self.property(*q);
                    let values = self.values(f, *q).into_iter().filter(fits);
                    out.extend(values.map(|v| (s.clone(), p.clone(), v)));
                }
                Some(_) => {}
            }
            if self.has_undeclared {
                let (t, r) = f.position();
                let place = Blank {
                    root: Root::Fragment(t, r),
                    path: [].into(),
                };
                for (n, u) in f.undeclared().enumerate() {
                    let p = self.intern_text(u.predicate);
                    if w.p.is_none_or(|x| *x == p) {
                        let v = self.statement(&u, &place, n);
                        if fits(&v) {
                            out.push((s.clone(), p, v));
                        }
                    }
                }
            }
        }
        if !self.objects_too.is_empty() {
            // it is also a model
            let w = Wanted { s: Some(&s), ..*w };
            out.extend(self.headers.find(&w, scope));
        }
    }
    /// Type of a property in a header, which some profile sets declare.
    fn primitive(&self, predicate: &str) -> Primitive {
        let set = self.ds.profile_set();
        match set.property_by_iri(predicate) {
            Some(PropertyId::Attribute(a)) if !self.text => match set.attribute(a).datatype() {
                Datatype::Primitive(p) => p,
                _ => Primitive::String,
            },
            _ => Primitive::String,
        }
    }
    /// Value of statement `n` at a place.
    fn statement(&self, u: &Statement<'d>, place: &Blank, n: usize) -> Term<'d> {
        match &u.value {
            StatementValue::Object(o) => Term::Object(*o),
            StatementValue::Iri(i) => self.intern_text(i),
            StatementValue::Text {
                text,
                datatype,
                language,
            } => match (language, datatype) {
                (Some(l), _) => Term::Lang(Str::Ref(text), Language(Str::Ref(l))),
                (None, Some(d)) => Term::typed(Str::Ref(text), d),
                (None, None) => Term::literal(Str::Ref(text), self.primitive(u.predicate)),
            },
            _ => Term::Blank(place.inside(n)),
        }
    }

    fn schema(&self, w: &Wanted<'_, 'd>, out: &mut Vec<Triple<'d>>) {
        if w.p.is_some_and(|p| self.role(p) != Term::SubClassOf) {
            return;
        }
        let set = self.ds.profile_set();
        let class = |t: &Term<'d>| match self.role(t) {
            Term::Class(c) => Some(c),
            _ => None,
        };
        let sub = self.canonical(Term::SubClassOf);
        let mut add = |c: Class<'_>, d: Class<'_>| {
            let t = (self.class(c.id()), sub.clone(), self.class(d.id()));
            if w.fits(&t) {
                out.push(t);
            }
        };
        match (w.s, w.o) {
            (Some(s), _) => {
                if let Some(c) = class(s).map(|c| set.class(c)) {
                    c.superclasses().for_each(|d| add(c, d));
                }
            }
            (None, Some(o)) => {
                if let Some(d) = class(o).map(|c| set.class(c)) {
                    d.descendants().for_each(|c| {
                        if c.superclasses().any(|x| x.id() == d.id()) {
                            add(c, d);
                        }
                    });
                }
            }
            (None, None) => {
                for c in set.classes() {
                    c.superclasses().for_each(|d| add(c, d));
                }
            }
        }
    }

    // --- what has to be listed

    fn header(&self, i: Instance<'d>, out: &mut Extra<'d>) {
        let place = Blank {
            root: Root::Header(i.id().index() as u32),
            path: [].into(),
        };
        let statements: Vec<_> = i.header().collect();
        let id = i.info().model.as_deref().filter(|m| !m.is_empty());
        if id.is_none() && statements.is_empty() {
            return;
        }
        let model = id.map_or_else(|| nameless(i), |id| self.intern_text(id));
        let starts = |n: &[&str]| {
            let mut all = statements.iter();
            all.any(|s| n.iter().any(|n| s.predicate.starts_with(n)))
        };
        // as the writer does
        let class = match !starts(&[MD]) && starts(&[DCAT, DCT]) {
            true => format!("{DCAT}Dataset"),
            false => format!("{MD}FullModel"),
        };
        let class = self.intern_iri(&class);
        out.add((model.clone(), self.canonical(Term::Type), class), i.id());
        self.list(&model, &place, &statements, i.id(), true, out);
    }
    /// Adds statements, and those inside them. `own`: also those directly at the place.
    fn list(
        &self,
        s: &Term<'d>,
        place: &Blank,
        statements: &[Statement<'d>],
        i: InstanceId,
        own: bool,
        out: &mut Extra<'d>,
    ) {
        for (n, u) in statements.iter().enumerate() {
            let v = self.statement(u, place, n);
            if own {
                out.add((s.clone(), self.intern_text(u.predicate), v.clone()), i);
            }
            if let StatementValue::Nested(inner) = &u.value {
                self.list(&v, &place.inside(n), inner, i, true, out);
            }
        }
    }
    fn find_loose(&self) -> Extra<'d> {
        let mut out = Extra::default();
        let set = self.ds.profile_set();
        for g in self.ds.groups() {
            let i = g.instance().id();
            if !self.default.has(i) && !self.graphs.iter().any(|x| x.scope.has(i)) {
                continue;
            }
            let attributes: Vec<_> = g
                .properties()
                .filter_map(|p| match p {
                    PropertyId::Attribute(a) => Some(a),
                    PropertyId::End(_) => None,
                })
                .filter(|a| matches!(set.attribute(*a).datatype(), Datatype::Compound(_)))
                .collect();
            if attributes.is_empty() && !g.has_undeclared() {
                continue;
            }
            for f in g.fragments() {
                for a in &attributes {
                    for v in f.values_of(*a) {
                        if let Value::Compound(c) = v {
                            self.list_compound(c, i, &mut out);
                        }
                    }
                }
                if g.has_undeclared() {
                    let (t, r) = f.position();
                    let place = Blank {
                        root: Root::Fragment(t, r),
                        path: [].into(),
                    };
                    let all: Vec<_> = f.undeclared().collect();
                    let s = Term::Object(f.object().id());
                    self.list(&s, &place, &all, i, true, &mut out);
                }
            }
        }
        out
    }
    fn find_strays(&self) -> Extra<'d> {
        let mut out = Extra::default();
        let set = self.ds.profile_set();
        for g in self.ds.groups() {
            let attributes = g.properties().filter_map(|p| match p {
                PropertyId::Attribute(a) => Some(a),
                PropertyId::End(_) => None,
            });
            let of_enumeration =
                |a: &AttrId| matches!(set.attribute(*a).datatype(), Datatype::Enumeration(_));
            for a in attributes.filter(of_enumeration) {
                for f in g.fragments() {
                    let texts = f.values_of(a).filter_map(|v| match v {
                        Value::Invalid(s) => Some(self.intern_text(s)),
                        _ => None,
                    });
                    for v in texts.filter(|v| matches!(v, Term::Object(_) | Term::Class(_))) {
                        let p = self.property(PropertyId::Attribute(a));
                        let s = Term::Object(f.object().id());
                        out.add((s, p, v), g.instance().id());
                    }
                }
            }
        }
        out
    }
    fn list_compound(&self, c: Compound<'d>, i: InstanceId, out: &mut Extra<'d>) {
        let place = compound(c);
        let s = Term::Blank(place.clone());
        if let Some(class) = c.class() {
            let t = (s.clone(), self.canonical(Term::Type), self.class(class));
            out.add(t, i);
        }
        for (a, v) in c.values() {
            let datatype = self.ds.profile_set().attribute(a).datatype();
            let p = self.property(PropertyId::Attribute(a));
            out.add((s.clone(), p, self.value(v, datatype)), i);
            if let Value::Compound(inner) = v {
                self.list_compound(inner, i, out);
            }
        }
        let undeclared: Vec<_> = c.undeclared().collect();
        self.list(&s, &place, &undeclared, i, true, out);
    }
}
fn compound(c: Compound<'_>) -> Blank {
    let (t, r) = c.position();
    Blank {
        root: Root::Compound(t, r),
        path: [].into(),
    }
}

impl<'d> QueryableDataset<'d> for View<'d> {
    type InternalTerm = Term<'d>;
    type Error = Infallible;

    fn internal_quads_for_pattern(
        &self,
        s: Option<&Term<'d>>,
        p: Option<&Term<'d>>,
        o: Option<&Term<'d>>,
        graph: Option<Option<&Term<'d>>>,
    ) -> impl Iterator<Item = Result<InternalQuad<Term<'d>>, Infallible>> + use<'d> {
        let sub = self.inner.canonical(Term::SubClassOf);
        let classes = matches!(p, Some(Term::Iri(i)) if **i == *HIERARCHY);
        let w = Wanted {
            s,
            p: if classes { Some(&sub) } else { p },
            o,
        };
        let is_focus = |p: &Term<'d>| matches!(p, Term::Iri(i) if **i == *FOCUS);
        let about = self.about.as_deref();
        let default = about.map_or(&self.inner.default, |a| &a.around.scope);
        let find = |scope: &Scope| -> Triples<'d> {
            if let (Some(p), Some(a)) = (w.p, about)
                && is_focus(p)
            {
                let nodes = a.nodes.iter().flat_map(|n| n.find(w.o));
                let nodes: Vec<_> = nodes.map(|n| (p.clone(), p.clone(), n)).collect();
                return Box::new(nodes.into_iter());
            }
            self.find(w, scope, classes)
        };
        // the evaluator compares it with what it asked for
        let asked = p.filter(|_| classes).cloned();
        let quad = |g: Option<Term<'d>>| {
            let asked = asked.clone();
            move |(subject, predicate, object)| {
                Ok(InternalQuad {
                    subject,
                    predicate: asked.clone().unwrap_or(predicate),
                    object,
                    graph_name: g.clone(),
                })
            }
        };
        // the classes, for paths without steps
        let mut nodes = vec![];
        if w.p.is_none() && self.hierarchy {
            let mut found = vec![];
            self.inner.schema(&w, &mut found);
            let graphs = match graph {
                Some(None) => vec![None],
                Some(Some(g @ Term::Iri(name))) if **name == *WIDE => vec![Some(g.clone())],
                _ => {
                    let graphs = self.graphs(graph.flatten());
                    graphs.into_iter().map(|g| Some(g.0)).collect()
                }
            };
            let hidden = || Term::Iri(Str::Ref(HIERARCHY));
            for g in graphs {
                let found = found.iter().cloned();
                nodes.extend(found.map(|(s, _, o)| (s, hidden(), o)).map(quad(g)));
            }
        }
        let all: Box<dyn Iterator<Item = _> + 'd> = match graph {
            Some(None) => Box::new(find(default).map(quad(None))),
            Some(Some(g @ Term::Iri(name))) if **name == *WIDE => match about {
                Some(a) if !w.p.is_some_and(is_focus) => {
                    let all = self.find_around(w, &a.around, classes);
                    Box::new(all.map(quad(Some(g.clone()))))
                }
                _ => Box::new(find(default).map(quad(Some(g.clone())))),
            },
            _ => {
                let graphs = match graph.flatten() {
                    None => self.graphs_with(&w),
                    name => self.graphs(name),
                };
                let graphs = graphs.into_iter();
                let parts: Vec<_> = graphs
                    .map(|(name, scope)| find(&scope).map(quad(Some(name))))
                    .collect();
                Box::new(parts.into_iter().flatten())
            }
        };
        all.chain(nodes)
    }

    fn internal_named_graphs(
        &self,
    ) -> impl Iterator<Item = Result<Term<'d>, Infallible>> + use<'d> {
        let names = self.graphs(None).into_iter();
        let names: Vec<_> = names.map(|g| Ok(g.0)).collect();
        names.into_iter()
    }
    fn contains_internal_graph_name(&self, name: &Term<'d>) -> Result<bool, Infallible> {
        Ok(!self.graphs(Some(name)).is_empty())
    }

    fn internalize_term(&self, t: oxrdf::Term) -> Result<Term<'d>, Infallible> {
        Ok(self.intern(t))
    }
    fn externalize_term(&self, t: Term<'d>) -> Result<oxrdf::Term, Infallible> {
        Ok(self.term(&t))
    }

    // without going through text

    fn externalize_expression_term(&self, t: Term<'d>) -> Result<ExpressionTerm, Infallible> {
        Ok(match t {
            // 32 bits are few to calculate with
            Term::Float(x) => ExpressionTerm::DoubleLiteral(x.0.into()),
            Term::Decimal(Decimal::Exact(x, _)) => ExpressionTerm::DecimalLiteral(x),
            Term::Decimal(Decimal::Large(x)) => ExpressionTerm::DoubleLiteral(x.into()),
            Term::DateTime(t) => ExpressionTerm::DateTimeLiteral(t.value),
            Term::Integer(i) => ExpressionTerm::IntegerLiteral(i.into()),
            Term::Boolean(b) => ExpressionTerm::BooleanLiteral(b.into()),
            Term::Text(s, Primitive::String) => ExpressionTerm::StringLiteral(s.to_string()),
            t => self.term_with(&t, str::to_ascii_lowercase).into(),
        })
    }
    fn internalize_expression_term(&self, t: ExpressionTerm) -> Result<Term<'d>, Infallible> {
        Ok(match t {
            ExpressionTerm::DoubleLiteral(x) => Term::Float(Float(x.into())),
            ExpressionTerm::DecimalLiteral(x) => Term::Decimal(x.into()),
            ExpressionTerm::DateTimeLiteral(value) => Term::DateTime(
                DateTime {
                    text: value.to_string().into(),
                    value,
                }
                .into(),
            ),
            ExpressionTerm::IntegerLiteral(i) => Term::Integer(i.into()),
            ExpressionTerm::BooleanLiteral(b) => Term::Boolean(b.into()),
            ExpressionTerm::StringLiteral(s) => Term::Text(s.into(), Primitive::String),
            t => self.intern(t.into()),
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use cimhare_io::{Input, ReadOptions, read};
    use cimhare_meta::{ProfileSet, Registry, Source};
    use std::path::{Path, PathBuf};

    const NS: &str = "http://example.org/cim#";

    fn small_set() -> Registry {
        let f = |name: &str, data: &str| Source::Bytes {
            name: name.into(),
            data: data.into(),
        };
        let eq = include_str!("../../../tests/data/rdfs/new-eq.rdf");
        let ssh = include_str!("../../../tests/data/rdfs/old-ssh.rdf");
        let mut r = Registry::new();
        r.load("test", &[f("eq", eq), f("ssh", ssh)]).unwrap();
        r
    }
    /// Repeats between files, compounds, undeclared and nested values, values that are not valid, an unknown
    /// class, a class that is also an object, and a model that is one.
    fn small_files() -> Vec<(String, Vec<u8>)> {
        let file = |name: &str, body: &str| {
            let data = format!(
                r##"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:c="{NS}" xmlns:x="http://example.org/ext#" xmlns:md="http://iec.ch/TC57/61970-552/ModelDescription/1#">
                <md:FullModel rdf:about="urn:uuid:{name}"><md:Model.profile>http://example.org/EQ/1.2</md:Model.profile><md:Model.DependentOn rdf:resource="urn:uuid:a"/></md:FullModel>{body}</rdf:RDF>"##
            );
            (name.to_owned(), data.into_bytes())
        };
        let a = r##"
          <c:Line rdf:ID="_1"><c:Line.r>1.5</c:Line.r><c:Thing.name>één</c:Thing.name><x:Thing.color rdf:resource="http://example.org/cim#Color.red"/><x:Line.r>5</x:Line.r></c:Line>
          <c:Line rdf:ID="_2"><c:Line.r>abc</c:Line.r><c:Line.address><c:Address><c:Address.x>street</c:Address.x></c:Address></c:Line.address></c:Line>
          <x:New rdf:ID="_n"><x:New.to rdf:resource="#_1"/><x:New.part rdf:parseType="Resource"><x:deep>1</x:deep><x:to rdf:resource="#_2"/></x:New.part></x:New>
          <x:New rdf:about="http://example.org/cim#Line"><c:Thing.name>class</c:Thing.name></x:New>
          <c:Pin rdf:ID="_p"><c:Pin.Line rdf:resource="#_1"/><c:Pin.Line rdf:resource="#_2"/></c:Pin>
          <x:Ref rdf:ID="_ref"><x:Ref.to rdf:resource="http://example.org/cim#Line.r"/><x:Ref.to rdf:resource="http://example.org/cim#Pin.Line"/><x:Ref.to rdf:resource="http://example.org/cim#Address.x"/><x:Ref.to rdf:resource="http://example.org/cim#Color.red"/><x:Ref.to rdf:resource="http://www.w3.org/1999/02/22-rdf-syntax-ns#type"/></x:Ref>
          <c:Line rdf:ID="_4"><x:Thing.color rdf:resource="#_1"/><c:Thing.name xml:lang="en-GB">four</c:Thing.name></c:Line>"##;
        let b = r##"
          <c:Line rdf:about="#_1"><c:Line.r>1.50</c:Line.r><c:Thing.name>other</c:Thing.name><x:Line.r>5</x:Line.r></c:Line>
          <c:Pin rdf:about="#_p"><c:Pin.Line rdf:resource="#_1"/></c:Pin>
          <x:New rdf:about="urn:uuid:a"><x:New.to rdf:resource="#_gone"/></x:New>
          <c:Pin rdf:ID="_s"><c:Pin.Line rdf:resource="#_gone"/></c:Pin>"##;
        vec![file("a", a), file("b", b)]
    }
    fn load(r: &Registry, files: &[(String, Vec<u8>)]) -> Dataset {
        let input = |(name, data): &(String, Vec<u8>)| Input::Bytes {
            name: name.clone(),
            data: data.clone(),
        };
        let inputs: Vec<_> = files.iter().map(input).collect();
        read(r, &inputs, &ReadOptions::default()).unwrap().dataset
    }
    fn entsoe() -> PathBuf {
        PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../ENTSOE"))
    }

    fn all<'d>(v: &View<'d>, s: &Scope) -> Vec<Triple<'d>> {
        let w = Wanted {
            s: None,
            p: None,
            o: None,
        };
        v.find(w, s, true).collect()
    }

    /// Every way to ask gives what the full list has, and each triple once.
    fn consistent(v: &View<'_>, samples: usize) {
        let graphs = v.inner.graphs.iter().map(|g| &g.scope);
        for scope in graphs.chain([&v.inner.default]) {
            let full = all(v, scope);
            let set: HashSet<_> = full.iter().cloned().collect();
            assert_eq!(set.len(), full.len(), "repeated triples");
            let step = (full.len() / samples).max(1);
            for t in full.iter().step_by(step) {
                for shape in 1..8 {
                    let part = |bit, x| (shape & bit != 0).then_some(x);
                    let w = Wanted {
                        s: part(1, &t.0),
                        p: part(2, &t.1),
                        o: part(4, &t.2),
                    };
                    // no graph is left out that has some
                    let known = v.graphs_with(&w);
                    let named = scope.key() != v.inner.default.key();
                    let found = known.iter().any(|(_, s)| s.key() == scope.key());
                    assert!(!named || found, "{shape} {t:?}");
                    // more than once: later searches use an index
                    for _ in 0..if shape == 6 { 7 } else { 1 } {
                        let found: Vec<_> = v.find(w, scope, true).collect();
                        let n = found.len();
                        let found: HashSet<_> = found.into_iter().collect();
                        assert_eq!(n, found.len(), "repeated for {shape} {t:?}");
                        let want = full.iter().filter(|x| w.fits(x)).count();
                        assert_eq!(want, n, "{shape} {t:?}");
                        assert!(found.iter().all(|x| set.contains(x)), "{shape} {t:?}");
                    }
                }
            }
        }
    }

    /// The triples of each file are those that a plain parser finds, with the types of the profiles.
    fn as_parsed(set: &ProfileSet, v: &View<'_>, files: &[(String, Vec<u8>)]) {
        assert_eq!(v.inner.graphs.len(), files.len());
        for (g, (name, data)) in v.inner.graphs.iter().zip(files) {
            let text = |t: &oxrdf::Term| match t {
                // nodes without a name are only counted
                oxrdf::Term::BlankNode(_) => "_".to_owned(),
                // the parser changes the case
                oxrdf::Term::Literal(l) if l.language().is_some() => {
                    t.to_string().to_ascii_lowercase()
                }
                t => t.to_string(),
            };
            let line = |t: [oxrdf::Term; 3]| t.each_ref().map(text).join(" ");
            let mut want = vec![];
            let parser = oxrdfxml::RdfXmlParser::new().with_base_iri(BASE).unwrap();
            // the reader keeps a reference that should be text as text
            let mut references = HashSet::new();
            for t in parser.for_slice(data) {
                let t = t.unwrap();
                let [s, p] = [t.subject.into(), t.predicate.into()].map(|x| v.term(&v.intern(x)));
                let mut o = v.intern(t.object.clone());
                if let oxrdf::Term::NamedNode(p) = &p
                    && let Some(PropertyId::Attribute(a)) = set.property_by_iri(p.as_str())
                    && let Datatype::Primitive(k) = set.attribute(a).datatype()
                {
                    match &o {
                        Term::Text(s, Primitive::String) => o = Term::literal(s.clone(), k),
                        _ if matches!(t.object, oxrdf::Term::NamedNode(_)) => {
                            references.insert((s.to_string(), p.to_string()));
                        }
                        _ => {}
                    }
                }
                want.push([s, p, v.term(&o)]);
            }
            let mut all = all(v, &g.scope);
            all.retain(|t| t.1 != Term::SubClassOf);
            let got: Vec<_> = all
                .iter()
                .map(|(s, p, o)| [v.term(s), v.term(p), v.term(o)])
                .collect();
            let lines = |all: Vec<[oxrdf::Term; 3]>| -> Vec<String> {
                let one = |[s, p, o]: [oxrdf::Term; 3]| match references
                    .contains(&(s.to_string(), p.to_string()))
                {
                    true => format!("{s} {p} reference"),
                    false => line([s, p, o]),
                };
                all.into_iter().map(one).collect()
            };
            let (mut want, mut got) = (lines(want), lines(got));
            want.sort();
            got.sort();
            // a file that says something twice says it once
            let named = |x: &mut Vec<String>| {
                let mut last = String::new();
                x.retain(|l| {
                    let same = *l == last && !l.contains("_ ") && !l.ends_with('_');
                    last.clone_from(l);
                    !same
                });
            };
            named(&mut want);
            named(&mut got);
            for (w, g) in want.iter().zip(&got) {
                assert_eq!(w, g, "{name}");
            }
            assert_eq!(want.len(), got.len(), "{name}");
        }
    }

    #[test]
    fn small() {
        let r = small_set();
        let files = small_files();
        let ds = load(&r, &files);
        for values in [Values::Typed, Values::Text] {
            let v = View::new(&ds, None, values, Graphs::Models);
            consistent(&v, usize::MAX);
            let one = ds.instances().last().unwrap().id();
            consistent(
                &View::new(&ds, Some(&[one]), values, Graphs::Models),
                usize::MAX,
            );
        }
        as_parsed(
            ds.profile_set(),
            &View::new(&ds, None, Values::Typed, Graphs::Models),
            &files,
        );
        // terms survive the way out and back
        let v = View::new(&ds, None, Values::Typed, Graphs::Models);
        for (s, p, o) in all(&v, &v.inner.default) {
            for t in [s, p, o] {
                assert_eq!(v.intern(v.term(&t)), t);
                let e = v.externalize_expression_term(t.clone()).unwrap();
                assert_eq!(v.internalize_expression_term(e).unwrap(), t);
            }
        }
    }

    fn xml_files(dir: &Path, out: &mut Vec<(String, Vec<u8>)>) {
        let mut all: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        all.sort();
        for p in all
            .iter()
            .filter(|p| p.extension().is_some_and(|e| e == "xml"))
        {
            out.push((p.display().to_string(), std::fs::read(p).unwrap()));
        }
    }
    /// Skipped without the files of ENTSO-E.
    #[test]
    fn published() {
        let cgmes = "profiles/cgmes-3.0/CGMES/RDFS";
        let nc = ["profiles/ncp-2.5.0/NCP/RDFS", "profiles/ncp-2.5.0/NCP/PROF"];
        let v3 =
            "conformity/3.0/casv3/CGMES_ConformityAssessmentScheme_TestConfigurations_v3-0-3/v3.0";
        let grid = "models/relicapgrid/Instance";
        let models: [(&[&str], String); 5] = [
            (
                &[cgmes],
                format!("{v3}/MicroGrid/MicroGid-BaseCase/MicroGrid-BaseCase-Merged"),
            ),
            (&[cgmes], format!("{v3}/FullGrid/FullGrid-Merged")),
            (
                &[cgmes, nc[0], nc[1]],
                format!("{grid}/Espheim/NetworkCode/cimxml"),
            ),
            (
                &[cgmes, nc[0], nc[1]],
                format!("{grid}/Belgovia/Grid/cimxml"),
            ),
            // the Network Codes refer to properties, which are objects then
            (
                &[cgmes, nc[0], nc[1]],
                format!("{grid}/Belgovia/Grid/cimxml+{grid}/Belgovia/NetworkCode/cimxml"),
            ),
        ];
        let test = |(profiles, dir): &(&[&str], String)| {
            let dirs: Vec<_> = dir.split('+').map(|d| entsoe().join(d)).collect();
            if !dirs[0].is_dir() || !entsoe().join(profiles[0]).is_dir() {
                eprintln!("skipped: {dir}");
                return;
            }
            let mut r = Registry::new();
            let sources: Vec<_> = profiles
                .iter()
                .map(|p| Source::dir(entsoe().join(p)))
                .collect();
            r.load("set", &sources).unwrap();
            let mut files = vec![];
            for d in &dirs {
                xml_files(d, &mut files);
            }
            assert!(!files.is_empty(), "{dir}");
            let ds = load(&r, &files);
            let v = View::new(&ds, None, Values::Typed, Graphs::Models);
            as_parsed(ds.profile_set(), &v, &files);
            consistent(&v, 40);
            consistent(&View::new(&ds, None, Values::Text, Graphs::Models), 20);
        };
        std::thread::scope(|s| {
            for m in &models {
                s.spawn(move || test(m));
            }
        });
    }
}
