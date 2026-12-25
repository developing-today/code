# Research Supplement: EsotericSoftware Kryo -- JVM Binary Serialization & Pooling

- **Batch**: `21513-b174` (`offset-producer-seat`)
- **Track / Cells**: Track C (`C229`-`C231`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the [EsotericSoftware Kryo Repository](https://github.com/EsotericSoftware/kryo), [`DefaultInstantiatorStrategy.java`](https://github.com/EsotericSoftware/kryo/blob/master/src/com/esotericsoftware/kryo/util/DefaultInstantiatorStrategy.java), and Kryo concurrency/versioning notes ([Issue #357](https://github.com/EsotericSoftware/kryo/issues/357), [Issue #798](https://github.com/EsotericSoftware/kryo/issues/798)), covering deterministic class registration, object instantiation fallbacks, thread-safety constraints, and upgrade behavior in Kryo 5.

## 2. Class Registration & Compact Wire IDs (`C229`)

- **Deterministic integer class IDs**: When classes are registered via `kryo.register(SomeClass.class)`, Kryo assigns the next lowest available integer ID rather than writing full class names on the wire. Because implicit assignment depends on registration order, production systems either enforce identical registration order across all nodes or assign explicit stable IDs (`kryo.register(SomeClass.class, 9)`).
- **Registration enforcement & custom serializers**: Requiring registration prevents arbitrary unregistered class instantiation and keeps payloads compact; `setRegistrationRequired(false)` relaxes this at the cost of writing full class names. Callers can attach custom `Serializer<T>` implementations per class or implement `KryoSerializable` directly on domain types.

## 3. Instantiation Strategies & Kryo 5 Generics (`C230`)

- **ReflectASM + fallback instantiation**: `DefaultInstantiatorStrategy` constructs instances via a zero-argument constructor using ReflectASM (outside Android and GraalVM native images, and excluding non-static inner classes) or standard reflection. For classes lacking a no-arg constructor, configuring `new DefaultInstantiatorStrategy(new StdInstantiatorStrategy())` falls back to Objenesis-based instantiation without invoking constructors.
- **Kryo 5 generics optimization**: Kryo 5 enables generic type optimization by default (previously opt-in on `FieldSerializer` in Kryo 4), omitting redundant class tags when generic type parameters are `final`. Callers needing legacy wire compatibility or encountering generic-inference edge cases can disable it via `kryo.setOptimizedGenerics(false)`.

## 4. Thread-Safety & Pooling Discipline (`C231`)

- **Strictly non-thread-safe**: `Kryo`, `Input`, and `Output` instances are NOT thread-safe and must never be shared as `static final` singletons across concurrent threads. Even the backing `byte[]` passed to `Input` may be mutated temporarily and restored during deserialization, so the same buffer must not be read concurrently by separate threads.
- **Pooling vs `ThreadLocal`**: Because constructing a fresh `Kryo` instance with full serializer registrations is relatively heavyweight, multi-threaded JVM services isolate instances per thread via `ThreadLocal<Kryo>` or borrow/return them through Kryo's `Pool<Kryo>` (as well as pooled `Input`/`Output` buffers).

## 5. Actionable Engineering Takeaways

1. **Always assign explicit integer IDs in `kryo.register(cls, id)` for persisted or cross-version streams**: Prevents wire breakage when new classes are inserted into a shared registration list.
2. **Isolate `Kryo`, `Input`, and `Output` with `Pool<Kryo>` or `ThreadLocal`**: Never share a `Kryo` instance or `Input` `byte[]` buffer across concurrent threads.
3. **Configure `StdInstantiatorStrategy` as the fallback inside `DefaultInstantiatorStrategy`**: Preserves fast ReflectASM no-arg construction while cleanly handling third-party classes without no-arg constructors.

## 6. References

- [GitHub: EsotericSoftware/kryo](https://github.com/EsotericSoftware/kryo)
- [GitHub: `DefaultInstantiatorStrategy.java` (EsotericSoftware/kryo)](https://github.com/EsotericSoftware/kryo/blob/master/src/com/esotericsoftware/kryo/util/DefaultInstantiatorStrategy.java)
- [GitHub: EsotericSoftware/kryo Issue #357 (Threading & `Input` `byte[]` Constraints)](https://github.com/EsotericSoftware/kryo/issues/357)
- [GitHub: EsotericSoftware/kryo Issue #798 (Kryo 5 Optimized Generics & Pooling)](https://github.com/EsotericSoftware/kryo/issues/798)
