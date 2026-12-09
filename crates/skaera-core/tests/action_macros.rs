// The macros generate `skaera::...` paths, as apps see them through the
// `skaera` crate; here they reach the core directly.
extern crate skaera_core as skaera;

use skaera::{Action, actions};
use skaera_macros::register_action;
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

    #[derive(PartialEq, Clone, Deserialize, Action)]
    #[action(namespace = test_only)]
    #[serde(deny_unknown_fields)]
    struct AnotherAction;

    #[derive(PartialEq, Clone, skaera::private::serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct RegisterableAction {}

    register_action!(RegisterableAction);

    impl skaera::Action for RegisterableAction {
        fn boxed_clone(&self) -> Box<dyn skaera::Action> {
            unimplemented!()
        }

        fn partial_eq(&self, _action: &dyn skaera::Action) -> bool {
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

        fn build(_value: serde_json::Value) -> anyhow::Result<Box<dyn skaera::Action>>
        where
            Self: Sized,
        {
            unimplemented!()
        }
    }
}
