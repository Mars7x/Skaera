#[test]
fn test_derive_render() {
    use skaero_macros::Render;

    #[derive(Render)]
    struct _Element;
}
