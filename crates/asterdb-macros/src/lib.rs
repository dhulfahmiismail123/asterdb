#![forbid(unsafe_code)]

mod sql_macro;
mod table;

use proc_macro::TokenStream;
use sql_macro::expand_sql;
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

#[proc_macro]
pub fn sql(input: TokenStream) -> TokenStream {
    match expand_sql(input.into()) {
        Ok(ts) => ts.into(),
        Err(err) => err.to_compile_error().into(),
    }
}
