#[test]
fn test_derive_render() {
    use skaera_macros::Render;

    #[derive(Render)]
    struct _Element;
}
