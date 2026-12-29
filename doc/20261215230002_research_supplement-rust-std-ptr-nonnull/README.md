# Rust `std::ptr::NonNull<T>`: Covariance, Niche Optimization, and Safety

- **Batch**: `21513-b226` (`offset-producer-seat`, Track D `D298`-`D300`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: Rust Standard Library Documentation, _`std::ptr::NonNull`_ (`https://doc.rust-lang.org/std/ptr/struct.NonNull.html`)

## 1. Core Properties vs. `*mut T`

`NonNull<T>` (where `T: ?Sized`) is a wrapper around a raw pointer that behaves like `*mut T` with two critical extra properties:

1. **Non-zero niche**: The inner pointer is guaranteed never to be null. Thanks to Rust's null-pointer optimization, `size_of::<NonNull<T>>() == size_of::<Option<NonNull<T>>>()` and `align_of::<NonNull<T>>() == align_of::<Option<NonNull<T>>>()`.
2. **Covariance over `T`**: Unlike `*mut T` (which is **invariant** over `T`), `NonNull<T>` is **covariant** over `T`. This makes `NonNull<T>` the standard building block for owning collections (`Vec<T>`, `Box<T>`, `Unique`) that want subtyping variance over lifetimes.

**Variance footgun**: If a custom type uses `NonNull<T>` to allow _mutating_ a `T` through a shared handle (for example, an arena or interior-mutable cell), covariance can be unsound unless paired with `PhantomData<*mut T>` or `PhantomData<UnsafeCell<T>>` to restore invariance.

## 2. Construction and `NonNull::dangling()`

- `NonNull::new(ptr: *mut T) -> Option<NonNull<T>>`: Safe null-checked constructor.
- `unsafe { NonNull::new_unchecked(ptr) }`: Calling with `ptr::null_mut()` is immediate undefined behavior.
- `NonNull::dangling() -> NonNull<T>`: Returns a well-aligned, non-null pointer that is **not valid for non-zero-sized reads or writes**. It is used for lazily allocated containers (`Vec::new()`) and zero-length slices (`NonNull::slice_from_raw_parts(NonNull::dangling(), 0)`).
- **Never use `dangling()` as an uninitialized sentinel**: Its address can coincide with a real allocation, so lazy containers must track initialization separately (e.g., via `capacity == 0`).

## 3. Dereferencing (`as_ref`, `as_mut`), Pointer Arithmetic, and Strict Provenance

- `as_ref<'a>(&self) -> &'a T` and `as_mut<'a>(&mut self) -> &'a mut T` return references with an **unbounded lifetime `'a`** chosen by the caller; callers must manually uphold alignment, initialization, single-allocation bounds, and Rust's aliasing rules.
- Pointer offset operations (`offset`, `add`, `offset_from`) require offsets in bytes to fit in `isize`, remain within a single allocated object, and (for `offset_from`) be an exact multiple of `size_of::<T>()`.
- Strict Provenance methods such as `with_addr(self, addr: NonZero<usize>) -> NonNull<T>` allow modifying a pointer's address while preserving the provenance of `self`.
- **Primary Source**: Rust Standard Library Documentation, _`std::ptr::NonNull`_ (`https://doc.rust-lang.org/std/ptr/struct.NonNull.html`)
  **Variance footgun**: If a custom type uses `NonNull<T>` to allow _mutating_ a `T` through a shared handle (for example, an arena or interior-mutable cell), covariance can be unsound unless paired with `PhantomData<*mut T>` or `PhantomData<UnsafeCell<T>>` to restore invariance.
