#![forbid(unsafe_code)]

mod table;

use proc_macro::TokenStream;
use table::{TargetDialect, expand_table};

#[proc_macro_attribute]
pub fn sqlite_table(args: TokenStream, input: TokenStream) -> TokenStream {
    match expand_table(args.into(), input.into(), TargetDialect::Sqlite) {
        Ok(ts) => ts.into(),
        Err(err) => err.to_compile_error().into(),
    }
}

#[proc_macro_attribute]
pub fn pg_table(args: TokenStream, input: TokenStream) -> TokenStream {
    match expand_table(args.into(), input.into(), TargetDialect::Postgres) {
        Ok(ts) => ts.into(),
        Err(err) => err.to_compile_error().into(),
    }
}
