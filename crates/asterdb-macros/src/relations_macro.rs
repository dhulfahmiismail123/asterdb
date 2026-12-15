use proc_macro2::{Span, TokenStream};
use quote::{format_ident, quote};
use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::{Ident, Result, Token, Type, braced};

enum RelCardinality {
    One,
    Many,
}

struct RelField {
    rel_name: Ident,
    cardinality: RelCardinality,
    target_model: Type,
    from_table: Ident,
    from_col: Ident,
    to_table: Ident,
    to_col: Ident,
}

struct RelationGroup {
    source_table: Ident,
    fields: Vec<RelField>,
}

struct RelationsInput {
    groups: Vec<RelationGroup>,
}

impl Parse for RelationsInput {
    fn parse(input: ParseStream) -> Result<Self> {
        let mut groups = Vec::new();
        while !input.is_empty() {
            let source_table: Ident = input.parse()?;
            let content;
            braced!(content in input);
            let parsed_fields = Punctuated::<RelField, Token![,]>::parse_terminated(&content)?;
            groups.push(RelationGroup {
                source_table,
                fields: parsed_fields.into_iter().collect(),
            });
            if input.peek(Token![,]) {
                let _ = input.parse::<Token![,]>()?;
            }
        }
        Ok(Self { groups })
    }
}

impl Parse for RelField {
    fn parse(input: ParseStream) -> Result<Self> {
        let rel_name: Ident = input.parse()?;
        input.parse::<Token![:]>()?;
        let kind_ident: Ident = input.parse()?;
        let cardinality = match kind_ident.to_string().as_str() {
            "One" => RelCardinality::One,
            "Many" => RelCardinality::Many,
            other => {
                return Err(syn::Error::new(
                    kind_ident.span(),
                    format!("expected `One` or `Many`, found `{other}`"),
                ));
            }
        };
        input.parse::<Token![<]>()?;
        let target_model: Type = input.parse()?;
        input.parse::<Token![>]>()?;

        let content;
        braced!(content in input);

        let mut from_pair: Option<(Ident, Ident)> = None;
        let mut to_pair: Option<(Ident, Ident)> = None;

        while !content.is_empty() {
            let key: Ident = content.parse()?;
            content.parse::<Token![:]>()?;
            let tbl: Ident = content.parse()?;
            content.parse::<Token![.]>()?;
            let col: Ident = content.parse()?;
            match key.to_string().as_str() {
                "from" => from_pair = Some((tbl, col)),
                "to" => to_pair = Some((tbl, col)),
                other => {
                    return Err(syn::Error::new(
                        key.span(),
                        format!("unknown relation key `{other}`; expected `from` or `to`"),
                    ));
                }
            }
            if content.peek(Token![,]) {
                let _ = content.parse::<Token![,]>()?;
            }
        }

        let (from_table, from_col) = from_pair
            .ok_or_else(|| syn::Error::new(Span::call_site(), "missing `from: table.col`"))?;
        let (to_table, to_col) =
            to_pair.ok_or_else(|| syn::Error::new(Span::call_site(), "missing `to: table.col`"))?;

        Ok(Self {
            rel_name,
            cardinality,
            target_model,
            from_table,
            from_col,
            to_table,
            to_col,
        })
    }
}

pub fn expand_relations(input: TokenStream) -> Result<TokenStream> {
    let parsed: RelationsInput = syn::parse2(input)?;
    let mut out = TokenStream::new();

    for group in parsed.groups {
        let raw_src_ident = &group.source_table;
        let raw_name = raw_src_ident.to_string();
        let src_tbl = if raw_name.chars().next().is_some_and(|c| c.is_lowercase()) {
            let pascal: String = raw_name
                .split('_')
                .filter(|s| !s.is_empty())
                .map(|part| {
                    let mut chars = part.chars();
                    match chars.next() {
                        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                        None => String::new(),
                    }
                })
                .collect();
            format_ident!("{}Table", pascal, span = group.source_table.span())
        } else {
            group.source_table.clone()
        };
        let rel_struct_ident = format_ident!("{}Relations", src_tbl);

        let mut field_defs = Vec::new();
        let mut field_inits = Vec::new();
        let mut type_assertions = Vec::new();

        for field in &group.fields {
            let rel_name = &field.rel_name;
            let target_model = &field.target_model;
            let from_tbl = &field.from_table;
            let from_col = &field.from_col;
            let to_tbl = &field.to_table;
            let to_col = &field.to_col;

            let rel_ty = match field.cardinality {
                RelCardinality::One => quote! {
                    asterdb_orm::relational::RelationDef<
                        <#src_tbl as asterdb_orm::TableMeta>::Model,
                        #target_model,
                        asterdb_orm::relational::OneRel
                    >
                },
                RelCardinality::Many => quote! {
                    asterdb_orm::relational::RelationDef<
                        <#src_tbl as asterdb_orm::TableMeta>::Model,
                        #target_model,
                        asterdb_orm::relational::ManyRel
                    >
                },
            };

            let rel_ctor = match field.cardinality {
                RelCardinality::One => quote! {
                    asterdb_orm::relational::RelationDef::new_one(
                        stringify!(#rel_name),
                        #from_tbl.#from_col.col_ref(),
                        #to_tbl.#to_col.col_ref(),
                        <#target_model as asterdb_orm::relational::RelationalModel>::table_name(),
                        <#target_model as asterdb_orm::relational::RelationalModel>::all_columns(),
                    )
                },
                RelCardinality::Many => quote! {
                    asterdb_orm::relational::RelationDef::new_many(
                        stringify!(#rel_name),
                        #from_tbl.#from_col.col_ref(),
                        #to_tbl.#to_col.col_ref(),
                        <#target_model as asterdb_orm::relational::RelationalModel>::table_name(),
                        <#target_model as asterdb_orm::relational::RelationalModel>::all_columns(),
                    )
                },
            };

            field_defs.push(quote! {
                pub #rel_name: #rel_ty,
            });
            field_inits.push(quote! {
                #rel_name: #rel_ctor,
            });

            type_assertions.push(quote! {
                asterdb_orm::relational::assert_relation_compatible(
                    &#raw_src_ident,
                    &#from_tbl.#from_col,
                    &#to_tbl.#to_col,
                );
            });
        }

        out.extend(quote! {
            #[derive(Debug, Clone, Copy)]
            #[allow(non_camel_case_types)]
            pub struct #rel_struct_ident {
                #(#field_defs)*
            }

            impl #rel_struct_ident {
                pub fn new() -> Self {
                    Self {
                        #(#field_inits)*
                    }
                }
            }

            impl asterdb_orm::relational::HasRelations for #src_tbl {
                type Relations = #rel_struct_ident;
                fn relations() -> Self::Relations {
                    #rel_struct_ident::new()
                }
            }

            const _: () = {
                #(#type_assertions)*
            };
        });
    }

    Ok(out)
}
