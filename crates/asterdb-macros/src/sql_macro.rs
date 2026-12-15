use proc_macro2::{Delimiter, Spacing, TokenStream, TokenTree};
use quote::quote;

enum SqlPiece {
    Literal(String),
    Interp(TokenStream),
}

pub fn expand_sql(input: TokenStream) -> syn::Result<TokenStream> {
    let mut pieces: Vec<SqlPiece> = Vec::new();
    let mut literal_buf = String::new();
    let mut prev_has_space = true;

    flatten_tokens(input, &mut pieces, &mut literal_buf, &mut prev_has_space)?;

    if !literal_buf.is_empty() {
        pieces.push(SqlPiece::Literal(literal_buf));
    }

    let push_stmts = pieces.into_iter().map(|piece| match piece {
        SqlPiece::Literal(s) => quote! {
            __frag.push_literal(#s);
        },
        SqlPiece::Interp(ts) => quote! {
            asterdb_orm::expr::SqlArg::append_to_fragment(#ts, &mut __frag);
        },
    });

    Ok(quote! {{
        let mut __frag = asterdb_orm::expr::SqlFragment::new();
        #(#push_stmts)*
        __frag
    }})
}

fn flatten_tokens(
    tokens: TokenStream,
    pieces: &mut Vec<SqlPiece>,
    literal_buf: &mut String,
    prev_has_space: &mut bool,
) -> syn::Result<()> {
    for tt in tokens {
        match tt {
            TokenTree::Group(group) if group.delimiter() == Delimiter::Brace => {
                if !literal_buf.is_empty() {
                    pieces.push(SqlPiece::Literal(std::mem::take(literal_buf)));
                }
                pieces.push(SqlPiece::Interp(group.stream()));
                *prev_has_space = false;
            }
            TokenTree::Group(group) => {
                let (open, close) = match group.delimiter() {
                    Delimiter::Parenthesis => ("(", ")"),
                    Delimiter::Bracket => ("[", "]"),
                    Delimiter::None => ("", ""),
                    Delimiter::Brace => unreachable!(),
                };
                literal_buf.push_str(open);
                *prev_has_space = true;
                flatten_tokens(group.stream(), pieces, literal_buf, prev_has_space)?;
                literal_buf.push_str(close);
                *prev_has_space = false;
            }
            TokenTree::Ident(ident) => {
                if !*prev_has_space {
                    literal_buf.push(' ');
                }
                literal_buf.push_str(&ident.to_string());
                *prev_has_space = false;
            }
            TokenTree::Literal(lit) => {
                if !*prev_has_space {
                    literal_buf.push(' ');
                }
                literal_buf.push_str(&lit.to_string());
                *prev_has_space = false;
            }
            TokenTree::Punct(punct) => {
                let ch = punct.as_char();
                let is_cmp_or_math = matches!(ch, '=' | '<' | '>' | '!' | '+' | '-' | '/' | '%');
                if is_cmp_or_math
                    && !*prev_has_space
                    && !matches!(literal_buf.chars().last(), Some('<' | '>' | '!' | '='))
                {
                    literal_buf.push(' ');
                }
                literal_buf.push(ch);
                if punct.spacing() == Spacing::Alone && (ch == ',' || is_cmp_or_math) {
                    literal_buf.push(' ');
                    *prev_has_space = true;
                } else {
                    *prev_has_space = false;
                }
            }
        }
    }
    Ok(())
}
