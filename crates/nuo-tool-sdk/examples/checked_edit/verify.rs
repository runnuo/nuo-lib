//! Run fixed tests on the edited WebAssembly text without host imports.
use wasmi::{Config, EnforcedLimits, Engine, Linker, Module, Store, StoreLimitsBuilder, TrapCode};

pub(super) const MAX_SOURCE_BYTES: usize = 16 * 1024;

pub(super) fn verify(source: &str) -> Result<(), String> {
    if source.len() > MAX_SOURCE_BYTES {
        return Err("WAT exceeds 16 KiB".into());
    }
    // Keep guest source and arbitrary names out of diagnostics sent to the model.
    let bytes = wat::parse_str(source).map_err(|_| "invalid WebAssembly text")?;
    let mut config = Config::default();
    config
        .enforced_limits(EnforcedLimits::strict())
        .allow_start_fn(false)
        .consume_fuel(true)
        .set_max_recursion_depth(32)
        .set_max_stack_height(64 * 1024);
    let engine = Engine::new(&config);
    let module = Module::new(&engine, bytes).map_err(|_| "WebAssembly validation failed")?;
    if module.imports().next().is_some() {
        return Err("imports are forbidden".into());
    }
    let limits = StoreLimitsBuilder::new()
        .instances(1)
        .memories(0)
        .tables(0)
        .build();
    let mut store = Store::new(&engine, limits);
    store.limiter(|limits| limits);
    // One deterministic execution budget shared across all test cases.
    store
        .set_fuel(10_000)
        .map_err(|_| "cannot set fuel limit")?;
    let instance = Linker::new(&engine)
        .instantiate_and_start(&mut store, &module)
        .map_err(|_| "module instantiation failed")?;
    let add = instance
        .get_typed_func::<(i32, i32), i32>(&store, "add")
        .map_err(|_| "expected export add(i32, i32) -> i32")?;

    for (a, b) in [
        (2, 3),
        (-3, -4),
        (-9, 4),
        (0, 0),
        (0, 17),
        (17, 0),
        (i32::MAX, 1),
        (i32::MIN, -1),
    ] {
        let expected = a.wrapping_add(b);
        let actual = add
            .call(&mut store, (a, b))
            .map_err(|e| match e.as_trap_code() {
                Some(TrapCode::OutOfFuel) => "add exhausted its fuel budget",
                _ => "add trapped",
            })?;
        if actual != expected {
            return Err(format!(
                "add({a}, {b}) returned {actual}, expected {expected}"
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{MAX_SOURCE_BYTES, verify};

    fn module(declarations: &str, body: &str) -> String {
        format!(
            r#"(module {declarations} (func (export "add") (param i32 i32) (result i32) {body}))"#
        )
    }

    const ADD: &str = "local.get 0 local.get 1 i32.add";

    #[test]
    fn checks_the_executed_result() {
        assert_eq!(verify(&module("", ADD)), Ok(()));
        assert_eq!(
            verify(&module("", "local.get 0 local.get 1 i32.sub")),
            Err("add(2, 3) returned -1, expected 5".into())
        );
    }

    #[test]
    fn stops_on_a_trap_or_infinite_loop() {
        assert_eq!(
            verify(&module("", "unreachable")),
            Err("add trapped".into())
        );
        assert_eq!(
            verify(&module("", "(loop (br 0)) unreachable")),
            Err("add exhausted its fuel budget".into())
        );
    }

    #[test]
    fn rejects_invalid_or_oversized_modules_and_missing_or_mistyped_exports() {
        for source in [
            "(module".to_string(),
            module("", "i64.const 0"),
            "(module)".to_string(),
            r#"(module (func (export "add")))"#.to_string(),
            module("", ADD) + &" ".repeat(MAX_SOURCE_BYTES),
        ] {
            assert!(verify(&source).is_err());
        }
    }

    #[test]
    fn rejects_imports_initializers_and_storage() {
        for declaration in [
            r#"(import "host" "callback" (func))"#,
            "(func $init) (start $init)",
            "(memory 1)",
            "(table 1 funcref)",
        ] {
            assert!(verify(&module(declaration, ADD)).is_err(), "{declaration}");
        }
    }
}
