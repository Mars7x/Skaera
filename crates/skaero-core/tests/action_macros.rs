// The macros generate `skaero::...` paths, as apps see them through the
// `skaero` crate; here they reach the core directly.
extern crate skaero_core as skaero;

use skaero::{Action, actions};
use skaero_macros::register_action;
use schemars::JsonSchema;
use serde::Deserialize;

#[test]
fn test_action_macros() {
    actions!(
        test_only,
        [
            SomeAction,
            /// Documented action
            SomeActionWithDocs,
        ]
    );

    #[derive(PartialEq, Clone, Deserialize, JsonSchema, Action)]
    #[action(namespace = test_only)]
    #[serde(deny_unknown_fields)]
    struct AnotherAction;

    #[derive(PartialEq, Clone, skaero::private::serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct RegisterableAction {}

    register_action!(RegisterableAction);

    impl skaero::Action for RegisterableAction {
        fn boxed_clone(&self) -> Box<dyn skaero::Action> {
            unimplemented!()
        }

        fn partial_eq(&self, _action: &dyn skaero::Action) -> bool {
            unimplemented!()
        }

        fn name(&self) -> &'static str {
            unimplemented!()
        }

        fn name_for_type() -> &'static str
        where
            Self: Sized,
        {
            unimplemented!()
        }

        fn build(_value: serde_json::Value) -> anyhow::Result<Box<dyn skaero::Action>>
        where
            Self: Sized,
        {
            unimplemented!()
        }
    }
}
