use crate::register_action::generate_register_action;
use proc_macro::TokenStream;
use proc_macro2::Ident;
use quote::{ToTokens, quote};
use syn::{Data, DeriveInput, LitStr, Token};

pub(crate) fn derive_action(input: TokenStream) -> TokenStream {
    let input = syn::parse_macro_input!(input as DeriveInput);

    let struct_name = &input.ident;
    let mut name_argument = None;
    let mut no_json = false;
    let mut no_register = false;
    let mut namespace = None;

    /*
    *
    * #[action()]
    * Struct Foo {
    *  bar: bool // is bar considered an attribute
    }
    */
    for attr in &input.attrs {
        if attr.path().is_ident("action") {
            let parsed = attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("name") {
                    if name_argument.is_some() {
                        return Err(meta.error("'name' argument specified multiple times"));
                    }
                    meta.input.parse::<Token![=]>()?;
                    let lit: LitStr = meta.input.parse()?;
                    name_argument = Some(lit);
                } else if meta.path.is_ident("namespace") {
                    if namespace.is_some() {
                        return Err(meta.error("'namespace' argument specified multiple times"));
                    }
                    meta.input.parse::<Token![=]>()?;
                    let ident: Ident = meta.input.parse()?;
                    namespace = Some(ident.to_string());
                } else if meta.path.is_ident("no_json") {
                    if no_json {
                        return Err(meta.error("'no_json' argument specified multiple times"));
                    }
                    no_json = true;
                } else if meta.path.is_ident("no_register") {
                    if no_register {
                        return Err(meta.error("'no_register' argument specified multiple times"));
                    }
                    no_register = true;
                } else {
                    let path = meta.path.to_token_stream().to_string().replace(' ', "");
                    return Err(meta.error(format!(
                        "'{path}' argument not recognized, expected \
                        'name', 'namespace', 'no_json' or 'no_register'"
                    )));
                }
                Ok(())
            });
            if let Err(error) = parsed {
                return error.to_compile_error().into();
            }
        }
    }

    let name = match name_argument {
        Some(lit) => {
            let name = lit.value();
            if name.contains("::") {
                return syn::Error::new(
                    lit.span(),
                    format!(
                        "`name = \"{name}\"` must not contain `::`, \
                        give the part before it as `namespace` instead"
                    ),
                )
                .to_compile_error()
                .into();
            }
            name
        }
        None => struct_name.to_string(),
    };

    let full_name = if let Some(namespace) = namespace {
        format!("{namespace}::{name}")
    } else {
        name
    };

    let is_unit_struct = matches!(&input.data, Data::Struct(data) if data.fields.is_empty());

    let build_fn_body = if no_json {
        let error_msg = format!("{} cannot be built from JSON", full_name);
        quote! { Err(skaera::private::anyhow::anyhow!(#error_msg)) }
    } else if is_unit_struct {
        quote! { Ok(Box::new(Self)) }
    } else {
        quote! { Ok(Box::new(skaera::private::serde_json::from_value::<Self>(_value)?)) }
    };

    let registration = if no_register {
        quote! {}
    } else {
        generate_register_action(struct_name)
    };

    TokenStream::from(quote! {
        #registration

        impl skaera::Action for #struct_name {
            fn name(&self) -> &'static str {
                #full_name
            }

            fn name_for_type() -> &'static str
            where
                Self: Sized
            {
                #full_name
            }

            fn partial_eq(&self, action: &dyn skaera::Action) -> bool {
                action
                    .as_any()
                    .downcast_ref::<Self>()
                    .map_or(false, |a| self == a)
            }

            fn boxed_clone(&self) -> Box<dyn skaera::Action> {
                Box::new(self.clone())
            }

            fn build(_value: skaera::private::serde_json::Value) -> skaera::Result<Box<dyn skaera::Action>> {
                #build_fn_body
            }
        }
    })
}
