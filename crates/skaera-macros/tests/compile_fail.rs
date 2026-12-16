//! The derives' mistakes are compile errors pointing at what's wrong, not panics. Each file in
//! `compile-fail/` must fail to build with the error in its `.stderr`; after changing a message,
//! `TRYBUILD=overwrite cargo test -p skaera-macros --test compile_fail` rewrites them.

#[test]
fn compile_fail() {
    trybuild::TestCases::new().compile_fail("tests/compile-fail/*.rs");
}
