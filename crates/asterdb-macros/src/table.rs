use proc_macro2::{Span, TokenStream};
use quote::{format_ident, quote};
use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::{
    Attribute, Data, DeriveInput, Expr, Fields, GenericArgument, Ident, Lit, LitBool, LitInt,
    LitStr, PathArguments, Token, Type, bracketed,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TargetDialect {
    Sqlite,
    Postgres,
}

struct TableArgs {
    table_name: LitStr,
    schema_name: Option<LitStr>,
}

impl Parse for TableArgs {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let table_name: LitStr = input.parse()?;
        let mut schema_name = None;
        while input.peek(Token![,]) {
            let _comma: Token![,] = input.parse()?;
            if input.is_empty() {
                break;
            }
            let key: Ident = input.parse()?;
            let _eq: Token![=] = input.parse()?;
            if key == "schema" {
                schema_name = Some(input.parse()?);
            } else {
                return Err(syn::Error::new(
                    key.span(),
                    format!("unknown #[table] argument `{key}`; expected `schema`"),
                ));
            }
        }
        Ok(Self {
            table_name,
            schema_name,
        })
    }
}

struct IndexMeta {
    name: String,
    columns: Vec<String>,
    unique: bool,
}

struct CheckMeta {
    name: String,
    expr: String,
}

#[derive(Default)]
struct ColumnMeta {
    primary_key: bool,
    auto_increment: bool,
    not_null_explicit: bool,
    unique: bool,
    default_sql_literal: Option<String>,
    has_default: bool,
    references: Option<(Ident, Ident)>,
    on_delete: Option<String>,
    renamed_from: Option<String>,
    varchar: Option<u32>,
    generated_as: Option<String>,
    generated_stored: bool,
    on_update_fn: Option<Expr>,
}

struct ParsedField {
    ident: Ident,
    vis: syn::Visibility,
    ty: Type,
    is_option: bool,
    inner_ty: Type,
    meta: ColumnMeta,
}

pub fn expand_table(
    args: TokenStream,
    input: TokenStream,
    dialect: TargetDialect,
) -> syn::Result<TokenStream> {
    let table_args: TableArgs = syn::parse2(args)?;
    if table_args.schema_name.is_some() && dialect == TargetDialect::Sqlite {
        return Err(syn::Error::new(
            table_args.table_name.span(),
            "custom `schema` namespace is only supported in `asterdb_orm::pg::table`",
        ));
    }

    let mut item: DeriveInput = syn::parse2(input)?;
    let struct_ident = item.ident.clone();
    let vis = item.vis.clone();
    let table_name_str = table_args.table_name.value();
    let schema_name_opt = table_args.schema_name.as_ref().map(LitStr::value);

    let mut indexes: Vec<IndexMeta> = Vec::new();
    let mut checks: Vec<CheckMeta> = Vec::new();
    let mut composite_pk: Vec<(Ident, String)> = Vec::new();
    let mut retained_attrs: Vec<Attribute> = Vec::new();

    for attr in &item.attrs {
        if attr.path().is_ident("index") {
            indexes.push(parse_index_attr(attr, false)?);
        } else if attr.path().is_ident("unique_index") {
            indexes.push(parse_index_attr(attr, true)?);
        } else if attr.path().is_ident("check") {
            checks.push(parse_check_attr(attr)?);
        } else if attr.path().is_ident("composite_pk") {
            composite_pk.extend(parse_composite_pk_attr(attr)?);
        } else {
            retained_attrs.push(attr.clone());
        }
    }
    item.attrs = retained_attrs;

    let Data::Struct(ref mut data_struct) = item.data else {
        return Err(syn::Error::new(
            struct_ident.span(),
            "#[table] can only be applied to a struct with named fields",
        ));
    };

    let Fields::Named(ref mut named_fields) = data_struct.fields else {
        return Err(syn::Error::new(
            struct_ident.span(),
            "#[table] requires named fields",
        ));
    };

    if named_fields.named.is_empty() {
        return Err(syn::Error::new(
            struct_ident.span(),
            "#[table] requires at least one column",
        ));
    }

    let mut parsed_fields = Vec::new();
    for field in &mut named_fields.named {
        let Some(field_ident) = field.ident.clone() else {
            return Err(syn::Error::new(field.span(), "expected named field"));
        };
        let (is_option, inner_ty) = unwrap_option_type(&field.ty);
        let mut col_meta = ColumnMeta::default();
        let mut clean_field_attrs = Vec::new();

        for attr in &field.attrs {
            if attr.path().is_ident("column") {
                parse_column_attr(attr, &mut col_meta, dialect)?;
            } else {
                clean_field_attrs.push(attr.clone());
            }
        }
        field.attrs = clean_field_attrs;

        if is_option && col_meta.not_null_explicit {
            return Err(syn::Error::new(
                field.ty.span(),
                "conflicting nullability: `Option<T>` field cannot use `#[column(not_null)]`",
            ));
        }

        parsed_fields.push(ParsedField {
            ident: field_ident,
            vis: field.vis.clone(),
            ty: field.ty.clone(),
            is_option,
            inner_ty,
            meta: col_meta,
        });
    }

    for (pk_ident, pk_name) in &composite_pk {
        if !parsed_fields.iter().any(|f| f.ident == *pk_ident) {
            return Err(syn::Error::new(
                pk_ident.span(),
                format!("unknown column `{pk_name}` in #[composite_pk]"),
            ));
        }
    }

    for idx in &indexes {
        for col_name in &idx.columns {
            if !parsed_fields.iter().any(|f| f.ident == col_name) {
                return Err(syn::Error::new(
                    struct_ident.span(),
                    format!("unknown column `{col_name}` in index `{}`", idx.name),
                ));
            }
        }
    }

    let new_struct_ident = format_ident!("New{}", struct_ident);
    let table_struct_ident = format_ident!("{}Table", struct_ident);
    let const_table_ident = format_ident!("{}", table_name_str);

    let mut new_struct_fields = Vec::new();
    let mut insert_push_stmts = Vec::new();
    let mut table_struct_fields = Vec::new();
    let mut table_const_inits = Vec::new();
    let mut all_col_names = Vec::new();
    let mut fk_assertions = Vec::new();
    let mut schema_col_inserts = Vec::new();
    let mut schema_fk_inserts = Vec::new();
    let mut schema_col_order = Vec::new();
    let mut on_update_hooks = Vec::new();

    for pf in &parsed_fields {
        let f_ident = &pf.ident;
        let f_vis = &pf.vis;
        let f_ty = &pf.ty;
        let f_name_str = f_ident.to_string();
        schema_col_order.push(quote! { #f_name_str.to_string() });
        all_col_names.push(quote! { #f_name_str });

        table_struct_fields.push(quote! {
            #f_vis #f_ident: asterdb_orm::Column<#table_struct_ident, #f_ty>
        });
        table_const_inits.push(quote! {
            #f_ident: asterdb_orm::Column::new(#table_name_str, #f_name_str)
        });

        if !pf.meta.auto_increment && pf.meta.generated_as.is_none() {
            let new_ty = if pf.is_option {
                quote! { #f_ty }
            } else if pf.meta.has_default {
                quote! { ::core::option::Option<#f_ty> }
            } else {
                quote! { #f_ty }
            };
            new_struct_fields.push(quote! {
                #f_vis #f_ident: #new_ty
            });

            if pf.meta.has_default && !pf.is_option {
                insert_push_stmts.push(quote! {
                    if let ::core::option::Option::Some(v) = self.#f_ident {
                        cols.push(#f_name_str);
                        vals.push(asterdb_core::SqlValue::from(v));
                    }
                });
            } else {
                insert_push_stmts.push(quote! {
                    cols.push(#f_name_str);
                    vals.push(asterdb_core::SqlValue::from(self.#f_ident));
                });
            }
        }

        if let Some((ref target_struct, ref target_col)) = pf.meta.references {
            let target_table_ident = format_ident!("{}Table", target_struct);
            let inner_ty = &pf.inner_ty;
            fk_assertions.push(quote! {
                const _: () = {
                    fn __asterdb_assert_fk<__Tbl, __TargetTy>(
                        _target: asterdb_orm::Column<__Tbl, __TargetTy>,
                    ) where
                        #inner_ty: asterdb_orm::SameColumnBase<__TargetTy>,
                    {
                    }
                    fn __asterdb_check_fk(t: &#target_table_ident) {
                        __asterdb_assert_fk(t.#target_col);
                    }
                };
            });

            let fk_name = format!("fk_{}_{}", table_name_str, f_name_str);
            let target_col_str = target_col.to_string();
            let on_delete_tokens = match &pf.meta.on_delete {
                Some(act) => quote! { ::core::option::Option::Some(#act.to_string()) },
                None => quote! { ::core::option::Option::None },
            };
            schema_fk_inserts.push(quote! {
                foreign_keys.insert(
                    #fk_name.to_string(),
                    asterdb_core::ForeignKeyDef {
                        name: #fk_name.to_string(),
                        column: #f_name_str.to_string(),
                        ref_table: <#target_table_ident as asterdb_orm::TableMeta>::table_name().to_string(),
                        ref_column: #target_col_str.to_string(),
                        on_delete: #on_delete_tokens,
                    },
                );
            });
        }

        if let Some(ref hook_expr) = pf.meta.on_update_fn {
            let inner_ty = &pf.inner_ty;
            on_update_hooks.push(quote! {
                const _: fn() -> #inner_ty = #hook_expr;
            });
        }

        let sql_col_type = map_rust_type_to_sql(&pf.inner_ty, dialect, pf.meta.varchar)?;
        let pk_bool = pf.meta.primary_key;
        let auto_inc_bool = pf.meta.auto_increment;
        let not_null_bool = !pf.is_option || pf.meta.primary_key;
        let unique_bool = pf.meta.unique;
        let default_tokens = match &pf.meta.default_sql_literal {
            Some(d) => quote! { ::core::option::Option::Some(#d.to_string()) },
            None => quote! { ::core::option::Option::None },
        };
        let gen_as_tokens = match &pf.meta.generated_as {
            Some(g) => quote! { ::core::option::Option::Some(#g.to_string()) },
            None => quote! { ::core::option::Option::None },
        };
        let gen_stored_bool = pf.meta.generated_stored;
        let renamed_tokens = match &pf.meta.renamed_from {
            Some(r) => quote! { ::core::option::Option::Some(#r.to_string()) },
            None => quote! { ::core::option::Option::None },
        };

        schema_col_inserts.push(quote! {
            columns.insert(
                #f_name_str.to_string(),
                asterdb_core::ColumnDef {
                    name: #f_name_str.to_string(),
                    col_type: #sql_col_type.to_string(),
                    primary_key: #pk_bool,
                    auto_increment: #auto_inc_bool,
                    not_null: #not_null_bool,
                    unique: #unique_bool,
                    default: #default_tokens,
                    generated_as: #gen_as_tokens,
                    generated_stored: #gen_stored_bool,
                    renamed_from: #renamed_tokens,
                },
            );
        });
    }

    let schema_opt_tokens = match &schema_name_opt {
        Some(s) => quote! { ::core::option::Option::Some(#s.to_string()) },
        None => quote! { ::core::option::Option::None },
    };

    let index_inserts: Vec<TokenStream> = indexes
        .iter()
        .map(|idx| {
            let name = &idx.name;
            let unique = idx.unique;
            let cols = &idx.columns;
            quote! {
                indexes.insert(
                    #name.to_string(),
                    asterdb_core::IndexDef {
                        name: #name.to_string(),
                        columns: vec![#(#cols.to_string()),*],
                        unique: #unique,
                    },
                );
            }
        })
        .collect();

    let check_inserts: Vec<TokenStream> = checks
        .iter()
        .map(|chk| {
            let name = &chk.name;
            let expr = &chk.expr;
            quote! {
                check_constraints.insert(
                    #name.to_string(),
                    asterdb_core::CheckConstraintDef {
                        name: #name.to_string(),
                        expr: #expr.to_string(),
                    },
                );
            }
        })
        .collect();

    let composite_pk_strings: Vec<String> = composite_pk.iter().map(|(_, s)| s.clone()).collect();

    Ok(quote! {
        #[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, sqlx::FromRow)]
        #item

        #[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
        #vis struct #new_struct_ident {
            #(#new_struct_fields,)*
        }

        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        #vis struct #table_struct_ident {
            #(#table_struct_fields,)*
        }

        #[allow(non_upper_case_globals)]
        #vis const #const_table_ident: #table_struct_ident = #table_struct_ident {
            #(#table_const_inits,)*
        };

        impl asterdb_orm::Insertable<#table_struct_ident> for #new_struct_ident {
            fn into_insert_parts(self) -> (::std::vec::Vec<&'static str>, ::std::vec::Vec<asterdb_core::SqlValue>) {
                let mut cols = ::std::vec::Vec::new();
                let mut vals = ::std::vec::Vec::new();
                #(#insert_push_stmts)*
                (cols, vals)
            }
        }

        impl asterdb_orm::TableMeta for #table_struct_ident {
            type Model = #struct_ident;

            fn table_name() -> &'static str {
                #table_name_str
            }

            fn all_columns() -> &'static [&'static str] {
                &[#(#all_col_names),*]
            }

            fn schema() -> asterdb_core::TableDef {
                let mut columns = ::std::collections::BTreeMap::new();
                #(#schema_col_inserts)*

                let mut indexes = ::std::collections::BTreeMap::new();
                #(#index_inserts)*

                let mut foreign_keys = ::std::collections::BTreeMap::new();
                #(#schema_fk_inserts)*

                let mut check_constraints = ::std::collections::BTreeMap::new();
                #(#check_inserts)*

                asterdb_core::TableDef {
                    name: #table_name_str.to_string(),
                    schema: #schema_opt_tokens,
                    columns,
                    column_order: vec![#(#schema_col_order),*],
                    indexes,
                    foreign_keys,
                    composite_pk: vec![#(#composite_pk_strings.to_string()),*],
                    check_constraints,
                }
            }
        }

        impl asterdb_orm::relational::RelationalModel for #struct_ident {
            type Table = #table_struct_ident;

            fn table_name() -> &'static str {
                #table_name_str
            }

            fn all_columns() -> &'static [&'static str] {
                &[#(#all_col_names),*]
            }
        }

        impl #table_struct_ident {
            pub fn table_schema(&self) -> asterdb_core::TableDef {
                <Self as asterdb_orm::TableMeta>::schema()
            }
        }

        #(#fk_assertions)*
        #(#on_update_hooks)*
    })
}

fn unwrap_option_type(ty: &Type) -> (bool, Type) {
    if let Type::Path(type_path) = ty
        && let Some(seg) = type_path.path.segments.last()
        && seg.ident == "Option"
        && let PathArguments::AngleBracketed(ref args) = seg.arguments
        && let Some(GenericArgument::Type(inner)) = args.args.first()
    {
        return (true, inner.clone());
    }
    (false, ty.clone())
}

fn map_rust_type_to_sql(
    ty: &Type,
    dialect: TargetDialect,
    varchar: Option<u32>,
) -> syn::Result<String> {
    let Type::Path(type_path) = ty else {
        return Ok("TEXT".to_string());
    };
    let Some(seg) = type_path.path.segments.last() else {
        return Ok("TEXT".to_string());
    };
    let ident_str = seg.ident.to_string();

    if let Some(len) = varchar {
        if dialect == TargetDialect::Sqlite {
            return Err(syn::Error::new(
                ty.span(),
                "`varchar` modifier is only supported in `asterdb_orm::pg::table`",
            ));
        }
        if ident_str != "String" {
            return Err(syn::Error::new(
                ty.span(),
                "`varchar` modifier can only be applied to `String` fields",
            ));
        }
        return Ok(format!("VARCHAR({len})"));
    }

    let mapped = match (dialect, ident_str.as_str()) {
        (TargetDialect::Sqlite, "i32" | "i64" | "bool") => "INTEGER",
        (TargetDialect::Sqlite, "f64") => "REAL",
        (TargetDialect::Sqlite, "Vec") => "BLOB",
        (TargetDialect::Sqlite, _) => "TEXT",
        (TargetDialect::Postgres, "i32") => "INTEGER",
        (TargetDialect::Postgres, "i64") => "BIGINT",
        (TargetDialect::Postgres, "String") => "TEXT",
        (TargetDialect::Postgres, "bool") => "BOOLEAN",
        (TargetDialect::Postgres, "f64") => "DOUBLE PRECISION",
        (TargetDialect::Postgres, "Vec") => "BYTEA",
        (TargetDialect::Postgres, "NaiveDateTime") => "TIMESTAMP",
        (TargetDialect::Postgres, "DateTime") => "TIMESTAMPTZ",
        (TargetDialect::Postgres, "Uuid") => "UUID",
        (TargetDialect::Postgres, "Value") => "JSONB",
        (TargetDialect::Postgres, other) => other,
    };

    Ok(mapped.to_string())
}

fn parse_column_attr(
    attr: &Attribute,
    meta: &mut ColumnMeta,
    dialect: TargetDialect,
) -> syn::Result<()> {
    attr.parse_nested_meta(|nested| {
        if nested.path.is_ident("primary_key") {
            meta.primary_key = true;
            return Ok(());
        }
        if nested.path.is_ident("auto_increment") {
            meta.auto_increment = true;
            return Ok(());
        }
        if nested.path.is_ident("not_null") {
            meta.not_null_explicit = true;
            return Ok(());
        }
        if nested.path.is_ident("unique") {
            meta.unique = true;
            return Ok(());
        }
        if nested.path.is_ident("default") {
            let val: Lit = nested.value()?.parse()?;
            meta.has_default = true;
            meta.default_sql_literal = Some(format_sql_default_literal(&val)?);
            return Ok(());
        }
        if nested.path.is_ident("default_sql") {
            let val: LitStr = nested.value()?.parse()?;
            meta.has_default = true;
            meta.default_sql_literal = Some(val.value());
            return Ok(());
        }
        if nested.path.is_ident("references") {
            let path: syn::Path = nested.value()?.parse()?;
            if path.segments.len() != 2 {
                return Err(syn::Error::new(
                    path.span(),
                    "expected `TargetTable::column_name` in `references`",
                ));
            }
            let target_struct = path.segments[0].ident.clone();
            let target_col = path.segments[1].ident.clone();
            meta.references = Some((target_struct, target_col));
            return Ok(());
        }
        if nested.path.is_ident("on_delete") {
            let val: LitStr = nested.value()?.parse()?;
            let lower = val.value().to_ascii_lowercase();
            match lower.as_str() {
                "cascade" | "set null" | "restrict" | "no action" => {
                    meta.on_delete = Some(lower);
                    return Ok(());
                }
                _ => {
                    return Err(syn::Error::new(
                        val.span(),
                        "invalid `on_delete` action; expected one of: `cascade`, `set null`, `restrict`, `no action`",
                    ));
                }
            }
        }
        if nested.path.is_ident("renamed_from") {
            let val: LitStr = nested.value()?.parse()?;
            meta.renamed_from = Some(val.value());
            return Ok(());
        }
        if nested.path.is_ident("varchar") {
            if dialect == TargetDialect::Sqlite {
                return Err(syn::Error::new(
                    nested.path.span(),
                    "`varchar` is only supported in `asterdb_orm::pg::table`",
                ));
            }
            let val: LitInt = nested.value()?.parse()?;
            meta.varchar = Some(val.base10_parse()?);
            return Ok(());
        }
        if nested.path.is_ident("generated_as") {
            let val: LitStr = nested.value()?.parse()?;
            meta.generated_as = Some(val.value());
            return Ok(());
        }
        if nested.path.is_ident("stored") {
            let val: LitBool = nested.value()?.parse()?;
            meta.generated_stored = val.value();
            return Ok(());
        }
        if nested.path.is_ident("on_update_fn") {
            let expr: Expr = nested.value()?.parse()?;
            meta.on_update_fn = Some(expr);
            return Ok(());
        }

        Err(syn::Error::new(
            nested.path.span(),
            "unknown #[column(...)] attribute modifier",
        ))
    })
}

fn format_sql_default_literal(lit: &Lit) -> syn::Result<String> {
    match lit {
        Lit::Str(s) => Ok(format!("'{}'", s.value().replace('\'', "''"))),
        Lit::Int(i) => Ok(i.base10_digits().to_string()),
        Lit::Float(f) => Ok(f.base10_digits().to_string()),
        Lit::Bool(b) => Ok(if b.value { "TRUE" } else { "FALSE" }.to_string()),
        _ => Err(syn::Error::new(
            lit.span(),
            "unsupported literal in `default = ...`",
        )),
    }
}

fn parse_index_attr(attr: &Attribute, unique: bool) -> syn::Result<IndexMeta> {
    let mut name: Option<String> = None;
    let mut columns: Option<Vec<String>> = None;

    attr.parse_nested_meta(|nested| {
        if nested.path.is_ident("name") {
            let val: LitStr = nested.value()?.parse()?;
            name = Some(val.value());
            return Ok(());
        }
        if nested.path.is_ident("columns") {
            let value_buf = nested.value()?;
            let content;
            bracketed!(content in value_buf);
            let list: Punctuated<LitStr, Token![,]> =
                content.parse_terminated(|input| input.parse::<LitStr>(), Token![,])?;
            columns = Some(list.into_iter().map(|s| s.value()).collect());
            return Ok(());
        }
        Err(syn::Error::new(
            nested.path.span(),
            "expected `name` or `columns` in index attribute",
        ))
    })?;

    let Some(idx_name) = name else {
        return Err(syn::Error::new(
            attr.span(),
            "index attribute requires `name = \"...\"`",
        ));
    };
    let Some(idx_cols) = columns else {
        return Err(syn::Error::new(
            attr.span(),
            "index attribute requires `columns = [...]`",
        ));
    };
    if idx_cols.is_empty() {
        return Err(syn::Error::new(
            attr.span(),
            "index `columns` must contain at least one column",
        ));
    }

    Ok(IndexMeta {
        name: idx_name,
        columns: idx_cols,
        unique,
    })
}

fn parse_check_attr(attr: &Attribute) -> syn::Result<CheckMeta> {
    let mut name: Option<String> = None;
    let mut expr: Option<String> = None;

    attr.parse_nested_meta(|nested| {
        if nested.path.is_ident("name") {
            let val: LitStr = nested.value()?.parse()?;
            name = Some(val.value());
            return Ok(());
        }
        if nested.path.is_ident("expr") {
            let val: LitStr = nested.value()?.parse()?;
            expr = Some(val.value());
            return Ok(());
        }
        Err(syn::Error::new(
            nested.path.span(),
            "expected `name` or `expr` in #[check]",
        ))
    })?;

    let Some(chk_name) = name else {
        return Err(syn::Error::new(
            attr.span(),
            "#[check] requires `name = \"...\"`",
        ));
    };
    let Some(chk_expr) = expr else {
        return Err(syn::Error::new(
            attr.span(),
            "#[check] requires `expr = \"...\"`",
        ));
    };

    Ok(CheckMeta {
        name: chk_name,
        expr: chk_expr,
    })
}

fn parse_composite_pk_attr(attr: &Attribute) -> syn::Result<Vec<(Ident, String)>> {
    let list: Punctuated<Ident, Token![,]> = attr.parse_args_with(Punctuated::parse_terminated)?;
    if list.is_empty() {
        return Err(syn::Error::new(
            Span::call_site(),
            "#[composite_pk] requires at least one column",
        ));
    }
    Ok(list
        .into_iter()
        .map(|ident| {
            let s = ident.to_string();
            (ident, s)
        })
        .collect())
}
