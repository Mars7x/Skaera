use proc_macro::TokenStream;
use quote::quote;
use syn::{DeriveInput, parse_macro_input};

use super::get_simple_attribute_field;

pub fn derive_visual_context(input: TokenStream) -> TokenStream {
    let ast = parse_macro_input!(input as DeriveInput);

    let Some(window_variable) = get_simple_attribute_field(&ast, "window") else {
        return quote! {
            compile_error!("Derive must have a #[window] attribute to detect the &mut Window field");
        }
        .into();
    };

    let Some(app_variable) = get_simple_attribute_field(&ast, "app") else {
        return quote! {
            compile_error!("Derive must have a #[app] attribute to detect the &mut App field");
        }
        .into();
    };

    let type_name = &ast.ident;
    let (impl_generics, type_generics, where_clause) = ast.generics.split_for_impl();

    let r#gen = quote! {
        impl #impl_generics skaero::VisualContext for #type_name #type_generics
        #where_clause
        {
            fn window_handle(&self) -> skaero::AnyWindowHandle {
                self.#window_variable.window_handle()
            }

            fn update_window_entity<T: 'static, R>(
                &mut self,
                entity: &skaero::Entity<T>,
                update: impl FnOnce(&mut T, &mut skaero::Window, &mut skaero::Context<T>) -> R,
            ) -> Self::Result<R> {
                skaero::AppContext::update_entity(self.#app_variable, entity, |entity, cx| update(entity, self.#window_variable, cx))
            }

            fn new_window_entity<T: 'static>(
                &mut self,
                build_entity: impl FnOnce(&mut skaero::Window, &mut skaero::Context<'_, T>) -> T,
            ) -> Self::Result<skaero::Entity<T>> {
                skaero::AppContext::new(self.#app_variable, |cx| build_entity(self.#window_variable, cx))
            }

            fn replace_root_view<V>(
                &mut self,
                build_view: impl FnOnce(&mut skaero::Window, &mut skaero::Context<V>) -> V,
            ) -> Self::Result<skaero::Entity<V>>
            where
                V: 'static + skaero::Render,
            {
                self.#window_variable.replace_root(self.#app_variable, build_view)
            }

            fn focus<V>(&mut self, entity: &skaero::Entity<V>) -> Self::Result<()>
            where
                V: skaero::Focusable,
            {
                let focus_handle = skaero::Focusable::focus_handle(entity, self.#app_variable);
                self.#window_variable.focus(&focus_handle)
            }
        }
    };

    r#gen.into()
}
