// SPDX-License-Identifier: GPL-3.0-or-later
//! `#[derive(Component)]` and `#[derive(Choice)]`. See `iterum-schema` for how to use them.
//!
//! Both refuse to compile when a setting has no help text, so a setting can't
//! be added without explaining it to the user.

use proc_macro::TokenStream;
use proc_macro2::{Span, TokenStream as Tokens};
use quote::quote;
use syn::{
    Attribute, Data, DeriveInput, Error, Expr, Fields, GenericArgument, Lit, LitStr, Meta, PathArguments, Result, Token, Type,
    parse_macro_input, punctuated::Punctuated, spanned::Spanned,
};

#[proc_macro_derive(Component, attributes(component, setting))]
pub fn component(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    expand_component(input).unwrap_or_else(Error::into_compile_error).into()
}

#[proc_macro_derive(Choice, attributes(choice))]
pub fn choice(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    expand_choice(input).unwrap_or_else(Error::into_compile_error).into()
}

/// `PreviewPanel` or `preview_panel` to `preview-panel`.
fn kebab(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.trim_start_matches("r#").chars().enumerate() {
        match c {
            '_' => out.push('-'),
            c if c.is_uppercase() => {
                if i > 0 && !out.ends_with('-') {
                    out.push('-');
                }
                out.extend(c.to_lowercase());
            }
            c => out.push(c),
        }
    }
    out
}

/// `corner-radius` to `Corner radius`.
fn title(kebab: &str) -> String {
    let words = kebab.replace('-', " ");
    let mut chars = words.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

fn docs(attrs: &[Attribute]) -> String {
    let lines: Vec<String> = attrs
        .iter()
        .filter(|a| a.path().is_ident("doc"))
        .filter_map(|a| match &a.meta {
            Meta::NameValue(nv) => match &nv.value {
                Expr::Lit(l) => match &l.lit {
                    Lit::Str(s) => Some(s.value().trim().to_string()),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        })
        .collect();
    lines.join("\n").replace("\n\n", "\u{0}").replace('\n', " ").replace('\u{0}', "\n\n").trim().to_string()
}

fn metas(attrs: &[Attribute], name: &str) -> Result<Vec<Meta>> {
    let mut all = Vec::new();
    for a in attrs.iter().filter(|a| a.path().is_ident(name)) {
        all.extend(a.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)?);
    }
    Ok(all)
}

fn text(e: &Expr) -> Result<String> {
    if let Expr::Lit(l) = e
        && let Lit::Str(s) = &l.lit
    {
        return Ok(s.value());
    }
    Err(Error::new(e.span(), "expected text in quotes"))
}

/// The `T` in `Vec<T>` or `Option<T>`.
fn inner<'a>(ty: &'a Type, wrapper: &str) -> Option<&'a Type> {
    let Type::Path(p) = ty else { return None };
    let last = p.path.segments.last()?;
    if last.ident != wrapper {
        return None;
    }
    let PathArguments::AngleBracketed(args) = &last.arguments else { return None };
    match args.args.first()? {
        GenericArgument::Type(t) => Some(t),
        _ => None,
    }
}

fn expand_component(input: DeriveInput) -> Result<Tokens> {
    let name = &input.ident;
    let Data::Struct(data) = &input.data else {
        return Err(Error::new(name.span(), "only a struct can be a component"));
    };
    let Fields::Named(fields) = &data.fields else {
        return Err(Error::new(name.span(), "settings need names"));
    };

    let mut node = kebab(&name.to_string());
    let mut heading = None;
    let mut group = String::new();
    let mut file = None;
    let mut bare = false;
    for m in metas(&input.attrs, "component")? {
        match &m {
            Meta::NameValue(nv) if nv.path.is_ident("name") => node = text(&nv.value)?,
            Meta::NameValue(nv) if nv.path.is_ident("title") => heading = Some(text(&nv.value)?),
            Meta::NameValue(nv) if nv.path.is_ident("group") => group = text(&nv.value)?,
            Meta::NameValue(nv) if nv.path.is_ident("file") => file = Some(text(&nv.value)?),
            Meta::Path(p) if p.is_ident("bare") => bare = true,
            m => return Err(Error::new(m.span(), "expected name, title, group, file or bare")),
        }
    }
    let heading = heading.unwrap_or_else(|| title(&node));
    let file = file.unwrap_or_else(|| node.clone());
    let help = docs(&input.attrs);
    if help.is_empty() {
        return Err(Error::new(name.span(), "explain this component to the user in a /// comment"));
    }

    let (mut infos, mut reads, mut writes, mut defaults) = (vec![], vec![], vec![], vec![]);
    for f in &fields.named {
        let ident = f.ident.as_ref().expect("named");
        let ty = &f.ty;
        let mut key = kebab(&ident.to_string());
        let mut label = None;
        let mut default = None;
        let (mut min, mut max, mut step, mut unit) = (quote!(None), quote!(None), quote!(None), String::new());
        let (mut advanced, mut records, mut merge, mut child, mut positional, mut identity) = (false, false, false, false, false, false);
        let mut kind = None;
        let mut suggest = String::new();
        for m in metas(&f.attrs, "setting")? {
            match &m {
                Meta::NameValue(nv) => {
                    let v = &nv.value;
                    if nv.path.is_ident("default") {
                        default = Some(quote!(::core::convert::Into::into(#v)));
                    } else if nv.path.is_ident("min") {
                        min = quote!(Some((#v) as f64));
                    } else if nv.path.is_ident("max") {
                        max = quote!(Some((#v) as f64));
                    } else if nv.path.is_ident("range") {
                        let Expr::Range(r) = v else { return Err(Error::new(v.span(), "expected a range such as 0..=100")) };
                        if !matches!(r.limits, syn::RangeLimits::Closed(_)) {
                            return Err(Error::new(v.span(), "use ..= so the largest value is clear"));
                        }
                        let (Some(a), Some(b)) = (&r.start, &r.end) else {
                            return Err(Error::new(v.span(), "a range needs both ends"));
                        };
                        min = quote!(Some((#a) as f64));
                        max = quote!(Some((#b) as f64));
                    } else if nv.path.is_ident("step") {
                        step = quote!(Some((#v) as f64));
                    } else if nv.path.is_ident("unit") {
                        unit = text(v)?;
                    } else if nv.path.is_ident("title") {
                        label = Some(text(v)?);
                    } else if nv.path.is_ident("node") {
                        key = text(v)?;
                    } else if nv.path.is_ident("suggest") {
                        suggest = text(v)?;
                    } else if nv.path.is_ident("kind") {
                        let k = syn::Ident::new(&text(v)?, Span::call_site());
                        kind = Some(quote!(::iterum_schema::TextKind::#k));
                    } else {
                        return Err(Error::new(nv.path.span(), "unknown setting option"));
                    }
                }
                Meta::Path(p) if p.is_ident("advanced") => advanced = true,
                Meta::Path(p) if p.is_ident("records") => records = true,
                Meta::Path(p) if p.is_ident("merge") => merge = true,
                Meta::Path(p) if p.is_ident("child") => child = true,
                Meta::Path(p) if p.is_ident("positional") => positional = true,
                Meta::Path(p) if p.is_ident("identity") => identity = true,
                m => return Err(Error::new(m.span(), "unknown setting option")),
            }
        }
        let help = docs(&f.attrs);
        if help.is_empty() {
            return Err(Error::new(ident.span(), "explain this setting to the user in a /// comment"));
        }
        let label = label.unwrap_or_else(|| title(&key));
        let default = default.unwrap_or_else(|| quote!(<#ty as ::core::default::Default>::default()));
        let kind = kind.map_or(quote!(None), |k| quote!(Some(#k)));
        let hints = quote!(::iterum_schema::Hints { min: #min, max: #max, step: #step, unit: #unit, text: #kind, suggest: #suggest });

        let (kind, read, write, optional);
        if records {
            let Some(item) = inner(ty, "Vec") else {
                return Err(Error::new(ty.span(), "records must be a Vec"));
            };
            optional = false;
            kind =
                quote!(::iterum_schema::Kind::Records { settings: &<#item as ::iterum_schema::Component>::info().settings, merge: #merge });
            read = quote!(::iterum_schema::records_from::<#item>(v));
            write = quote!(::iterum_schema::records_to::<#item>(&self.#ident));
        } else if let Some(item) = inner(ty, "Option") {
            optional = true;
            kind = quote!(<#item as ::iterum_schema::SettingType>::kind(&#hints));
            read = quote!(<#item as ::iterum_schema::SettingType>::from_value(v).map(Some));
            write = quote!(self.#ident.as_ref().map_or(::iterum_schema::Value::None, ::iterum_schema::SettingType::to_value));
        } else {
            optional = false;
            kind = quote!(<#ty as ::iterum_schema::SettingType>::kind(&#hints));
            read = quote!(<#ty as ::iterum_schema::SettingType>::from_value(v));
            write = quote!(::iterum_schema::SettingType::to_value(&self.#ident));
        }
        infos.push(quote! {
            ::iterum_schema::Setting {
                key: #key, title: #label, help: #help, kind: #kind,
                default: ::iterum_schema::Component::values(&defaults).remove(#key).expect("own setting"),
                optional: #optional, advanced: #advanced, child: #child, positional: #positional, identity: #identity,
            }
        });
        reads.push(quote! {
            if let Some(v) = values.get(#key) && let Some(v) = #read { out.#ident = v; }
        });
        writes.push(quote!(map.insert(#key, #write);));
        defaults.push(quote!(#ident: #default));
    }

    Ok(quote! {
        impl ::core::default::Default for #name {
            fn default() -> Self { Self { #(#defaults),* } }
        }
        impl ::iterum_schema::Component for #name {
            fn info() -> &'static ::iterum_schema::ComponentInfo {
                static INFO: ::std::sync::OnceLock<::iterum_schema::ComponentInfo> = ::std::sync::OnceLock::new();
                INFO.get_or_init(|| {
                    let defaults = <#name as ::core::default::Default>::default();
                    ::iterum_schema::ComponentInfo {
                        name: #node, title: #heading, help: #help, group: #group, file: #file, bare: #bare,
                        settings: vec![#(#infos),*],
                    }
                })
            }
            fn from_values(values: &::iterum_schema::Values) -> Self {
                let mut out = Self::default();
                #(#reads)*
                out
            }
            fn values(&self) -> ::iterum_schema::Values {
                let mut map = ::iterum_schema::Values::new();
                #(#writes)*
                map
            }
        }
    })
}

fn expand_choice(input: DeriveInput) -> Result<Tokens> {
    let name = &input.ident;
    let Data::Enum(data) = &input.data else {
        return Err(Error::new(name.span(), "only an enum can be a choice"));
    };
    let (mut options, mut from, mut to, mut idents) = (vec![], vec![], vec![], vec![]);
    for v in &data.variants {
        if !matches!(v.fields, Fields::Unit) {
            return Err(Error::new(v.span(), "a choice can't hold data"));
        }
        let ident = &v.ident;
        let mut value = kebab(&ident.to_string());
        let mut label = None;
        for m in metas(&v.attrs, "choice")? {
            match &m {
                Meta::NameValue(nv) if nv.path.is_ident("name") => value = text(&nv.value)?,
                Meta::NameValue(nv) if nv.path.is_ident("title") => label = Some(text(&nv.value)?),
                m => return Err(Error::new(m.span(), "expected name or title")),
            }
        }
        let help = docs(&v.attrs);
        if help.is_empty() {
            return Err(Error::new(ident.span(), "explain this choice to the user in a /// comment"));
        }
        let label = LitStr::new(&label.unwrap_or_else(|| title(&value)), Span::call_site());
        options.push(quote!(::iterum_schema::ChoiceInfo { value: #value, title: #label, help: #help }));
        from.push(quote!(#value => Some(Self::#ident)));
        to.push(quote!(Self::#ident => #value));
        idents.push(quote!(Self::#ident));
    }
    Ok(quote! {
        impl ::iterum_schema::Choice for #name {
            const OPTIONS: &'static [::iterum_schema::ChoiceInfo] = &[#(#options),*];
            const ALL: &'static [Self] = &[#(#idents),*];
            fn parse(text: &str) -> Option<Self> { match text { #(#from,)* _ => None } }
            fn as_str(&self) -> &'static str { match self { #(#to),* } }
        }
        impl ::iterum_schema::SettingType for #name {
            fn kind(_: &::iterum_schema::Hints) -> ::iterum_schema::Kind {
                ::iterum_schema::Kind::Choice(<Self as ::iterum_schema::Choice>::OPTIONS)
            }
            fn from_value(v: &::iterum_schema::Value) -> Option<Self> {
                match v { ::iterum_schema::Value::Text(t) => <Self as ::iterum_schema::Choice>::parse(t), _ => None }
            }
            fn to_value(&self) -> ::iterum_schema::Value {
                ::iterum_schema::Value::Text(::iterum_schema::Choice::as_str(self).to_string())
            }
        }
    })
}
