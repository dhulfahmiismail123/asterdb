use asterdb_core::CompiledQuery;
use std::marker::PhantomData;

#[derive(Debug, Clone)]
pub struct PreparedQuery<Out> {
    pub query: CompiledQuery,
    _marker: PhantomData<fn() -> Out>,
}

impl<Out> PreparedQuery<Out> {
    pub fn new(query: CompiledQuery) -> Self {
        Self {
            query,
            _marker: PhantomData,
        }
    }
}
