use crate::{
    graph::Graph,
    parser::{self, Facts, Flavor, Namespace, Relation},
};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[salsa::db]
pub(crate) trait Db: salsa::Database {
    fn counters(&self) -> &Counters;
}

#[derive(Default)]
pub(crate) struct Counters {
    pub parses: AtomicUsize,
    pub graphs: AtomicUsize,
}

#[salsa::db]
#[derive(Clone, Default)]
pub(crate) struct Database {
    storage: salsa::Storage<Self>,
    pub counts: Arc<Counters>,
}
#[salsa::db]
impl salsa::Database for Database {}
#[salsa::db]
impl Db for Database {
    fn counters(&self) -> &Counters {
        &self.counts
    }
}

#[salsa::input]
pub(crate) struct Source {
    #[returns(ref)]
    pub path: String,
    #[returns(ref)]
    pub text: String,
    #[returns(copy)]
    pub flavor: Flavor,
    #[returns(ref)]
    pub restored: Option<Arc<Facts>>,
}

#[salsa::input]
pub(crate) struct Inventory {
    #[returns(ref)]
    pub files: Vec<Source>,
}

#[salsa::tracked(returns(ref))]
pub(crate) fn facts(db: &dyn Db, file: Source) -> Arc<Facts> {
    if let Some(facts) = file.restored(db) {
        return facts.clone();
    }
    db.counters().parses.fetch_add(1, Ordering::Relaxed);
    Arc::new(parser::parse(file.text(db), file.flavor(db)))
}

// Keep positions out of the graph dependency. Ordinals map back to current spans.
#[salsa::tracked(returns(ref))]
pub(crate) fn exports(db: &dyn Db, file: Source) -> Vec<(Namespace, String)> {
    facts(db, file)
        .defs
        .iter()
        .map(|d| d.symbol.clone())
        .collect()
}
#[salsa::tracked(returns(ref))]
pub(crate) fn declarations(db: &dyn Db, file: Source) -> Vec<(Relation, String)> {
    facts(db, file).refs.iter().map(|r| r.key.clone()).collect()
}

#[salsa::tracked(returns(ref))]
pub(crate) fn graph(db: &dyn Db, inventory: Inventory) -> Graph {
    db.counters().graphs.fetch_add(1, Ordering::Relaxed);
    Graph::resolve(db, inventory.files(db))
}
