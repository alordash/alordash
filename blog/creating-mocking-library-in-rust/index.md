# Creating mocking library in Rust

Recently I published [`automock`](https://crates.io/crates/automock) - crate for creating mocks in Rust, and today I want to tell you how I made it. This is not an attempt to advertise it (if anything, the fewer people use it, the less time I will need to spend on its maintenance :P), I just thought that some problems that I encountered and their solutions might be interesting enough to share.

Here's example of how this crate can be used, to give you idea of what we will build. Take this mockable contract:

```rust
#[mock] // the magic
trait Worker {
    fn work(&self, v: i32) -> i32;
}

fn use_worker(worker: &dyn Worker, v: i32) -> i32 {
    worker.work(v) + 1
}
```

and its usage in tests:

```rust
// Arrange
let mut worker = WorkerMock::new();
worker.setup()
    .work(1).returns(10)  // when called as `worker.work(1)` it will return 10
    .work(2).returns(20); // when called as `worker.work(2)` it will return 20

// Act
let first  = use_worker(&worker, 1);
let second = use_worker(&worker, 2);

// Assert
assert_eq!(first,  10 + 1);
assert_eq!(second, 20 + 1);
worker.verify_calls(); // verify that `Worker::work` was called
```

Although `automock` is capable of mocking traits, structures and static associated or standalone functions, in this post I will mostly focus on trait mocking and mention few nuances that come up when you mock structure or static function. I also won't dive into code generation, because it is rather routine work - here, as in most cases, you first decide what final result should be, and then write code-gen procedural macro that transforms source syntax into target syntax.

## Table of Contents

- [How to mock something in Rust](#how-to-mock-something-in-rust)
- [API](#api)
- [Mock's Infrastructure](#mocks-infrastructure)
- [Summary](#summary)
- [Conclusion](#conclusion)

## How to mock something in Rust

Different languages mock code in different ways. In C# and Java, libraries use dynamic proxy generation, which lets you create contract implementation and its instance entirely at runtime. It works using [reflection](https://en.wikipedia.org/wiki/Reflective_programming) - mechanism that allows you to inspect and modify semantic model of code - and bytecode generation at runtime.

It is different from [procedural macros](https://doc.rust-lang.org/reference/procedural-macros.html) - they work with code's syntax, not semantics. Given some `struct SomeStruct { field: Foo }`, semantic model can answer questions like "does `SomeStruct` implement `SomeTrait`?" or "what is the size of `SomeStruct`?", while syntax model knows only its name, names of fields and _names_ of types used in fields - it has no idea what exactly `Foo` in `field: Foo` is (is it a struct? an enum? type alias?). In short, semantic model knows about all of crate's code, while syntax model knows only about piece of code that was fed to it.

If it worked in Rust, it would look something like this (assuming same `Worker` trait example):

```rust
fn use_worker(worker: &dyn Worker, v: i32) -> i32 {
  return worker.work(v) + 1;
}

// Arrange
let worker = Substitute.For<Worker>();  // one of impossible parts - you cannot
worker.setup().work(1).returns(10);     // pass trait as generic argument

// Act
let result = use_worker(&worker, 1);

// Assert
assert_eq!(result, 10 + 1);
worker.received().work(1, 1.time());
```

JavaScript and Python go the other way - thanks to dynamic nature of their objects, they can replace functions on objects as if they were regular fields. If it worked in Rust, it would look something like this:

```rust
struct WorkerImpl;  // some real `Worker` implementation
impl Worker for WorkerImpl {
    fn work(&self, v: i32) -> i32 {
        return 0;
    }
}

// Arrange
let mut worker = WorkerImpl::new();
worker.work = |&self, v| { // "mock" function
    return 10;
};

// Act
let result = use_worker(&worker, 1);

// Assert
assert_eq!(result, 10 + 1);
```

Both these approaches rely on managed runtime. C#/Java use it to dynamically create proxy classes - temporary mock implementations of some contract. JavaScript/Python use it to simply replace references to functions. But since Rust doesn't have managed runtime, we will need to use different approach - compile-time code substitution.

The idea is simple - we compile slightly different code for tests than for everything else. It looks roughly like this:

```rust
// mockable `Worker` implementation that exists only in test code
#[cfg(test)]
struct WorkerMock {
    pub return_value: i32,
    pub was_called: bool
}
#[cfg(test)]
impl WorkerMock {
    pub fn new() -> Self {
        return Self {
            return_value: 0,
            was_called: false
        };
    }
}
#[cfg(test)]
impl Worker for WorkerMock {
    fn work(&self, _: i32) -> i32 {
        self.was_called = true;     // actually this needs interior mutability, because without `&mut self` it won't compile,
        return self.return_value;   // but it doesn't matter right now, so we skip it for simplicity.
    }
}

// Arrange
let mut worker = WorkerMock::new();
worker.return_value = 42;

// Act
let result = use_worker(&worker, 1);

// Assert
assert_eq!(result, 42 + 1);
assert!(worker.was_called);
```

As you can see, it requires quite a lot of boilerplate. Also there is no guarantee that hand-written mock has no bugs, so ideally you would need tests for mocks themselves, which makes no sense. That's why one of main goals of mocking library is to generate this boilerplate correctly.

Best way to generate this boilerplate is with procedural macros: we give macro the syntax of what we want to mock, and it returns syntax of mockable version of that code. Basically, it reads trait's definition and creates mockable boilerplate version of it. This is one of simplest parts of mocking library: you take some `trait Trait { fn work(&self) -> i32; }`, replace `trait` with `struct`, append `Mock` to its name so you get `TraitMock`, and then just generate `impl` block that adds body to trait's function:

```rust
// turns this
trait Trait {
    fn work(&self) -> i32;
}

// into this
impl Trait for TraitMock {
    fn work(&self) -> i32 {
        self.was_called = true;
        return self.return_value;
    }
}
```

All of it is usually done using [`syn`](https://docs.rs/syn) and [`proc-macro2`](https://docs.rs/proc-macro2) crates. You can check their documentation if you want to get more familiar with AST processing in Rust.

Now let's talk about what our mocking library should look like from user's perspective.

## API

I wanted mock creation to be as simple and non-invasive as possible. User should need only minimal changes to source code to make it mockable. This is why we will aim to use only single `#[mock]` procedural macro attribute that makes everything it applies to (struct, trait, `impl` block, function) mockable, like this:

```rust
#[mock] // creates `WorkerMock`
trait Worker { fn work(&self, v: i32) -> i32; }
```

To control mock's behavior I propose following syntax:

```rust
let mut worker = WorkerMock::new();
worker.setup()  // separate function to tell `worker.work()` apart from `worker.setup().work()`
      .work(1).returns(2);
```

Basically we call `setup` function once and it returns some special type that allows us to configure our mock in a fluent-API style.

Now let's talk about how it all works under the hood.

## Mock's Infrastructure

Mock object must implement trait that it mocks. Inside trait's methods we must match argument values with predefined return values. We do this with `arguments -> return value` map, which I will call `FnConfig` because it configures how function's mock must behave. We must store it separately for each mock's method. This gives us nested map `function name -> arguments -> return value`, which looks roughly like this:

```rust
impl Worker for WorkerMock {
    fn work(&self, v: i32) -> i32 {
        let mut s = DefaultHasher::new();
        v.hash(&mut s);
        let args_hash = s.finish();
        let return_value = self.mock_data["work"][args_hash];   // mock_data["work"][v] -> FnConfig[v] -> return_value
        return return_value;
    }
}
```

Each argument contributes to `args_hash`. If `work` also had `v2` and `v3` arguments, we would add them to hash too: `v2.hash(&mut s)` and `v3.hash(&mut s)`. Of course, this approach is not ideal - it requires all arguments to implement `Hash`, can lead to hash collisions and does not allow custom predicates for argument matching, but for now it is enough; we will talk about how to improve it later.

Behavior is configured via `setup()` function. To tell `worker.work(...)` apart from `worker.setup().work(...)`, we create special `WorkerSetup` struct and return it from `setup()`:

```rust
let mut worker: WorkerMock = WorkerMock::new();
let mut worker_setup: WorkerSetup = worker.setup();
worker_setup.work(1).returns(2);
```

This `WorkerSetup` must edit same `mock_data` that is used by our `WorkerMock` instance. To share `mock_data`, we can store it in reference-counted pointer [`Rc`](https://doc.rust-lang.org/std/rc/struct.Rc.html), and then creating setup struct becomes very simple:

```rust
struct WorkerMock  { mock_data: Rc<MockData> }  // these two structs have literally same shape,
struct WorkerSetup { mock_data: Rc<MockData> }  // we separate them only for cleaner semantics
impl WorkerMock {
    pub fn setup(&self) -> WorkerSetup {
        WorkerSetup {
            mock_data: self.mock_data.clone()
        }
    }
}
```

We also need to store information about received calls to show meaningful error messages, for example when mock receives unexpected call:

```rust
// Arrange
let mut worker = WorkerMock::new();
worker.setup().work(1).returns(2);

// Act
worker.work(2); // error! did not expect to receive `2` as argument
```

or when expected call never happened:

```rust
// Arrange
let mut worker = WorkerMock::new();
worker.setup().work(1).returns(10)
              .work(2).returns(20);

// Act
worker.work(1);

// Assert
worker.verify_calls();  // error! mock should've been also called as `worker.work(2)`,
                        // but only `worker.work(1)` was received
```

This can be done by adding some `calls_descriptions: Vec<String>` field to `FnConfig`.

Together, this gives us following mock data structure:

```mermaid
flowchart LR
    subgraph WorkerMock
        mock_data
    end
    subgraph WorkerSetup
      setup_mock_data["mock_data"]
    end
    subgraph MockData
        fn_configs["fn_configs: Map#lt;FnName,#nbsp;FnConfig#gt;"]
    end
    subgraph FnConfig
      direction LR
      return_values["return_values: Map#lt;Arguments,#nbsp;ReturnValue#gt;"]
      calls_descriptions["calls_descriptions: Vec#lt;String#gt;"]
    end
    mock_data --> |Rc| MockData
    setup_mock_data --> |Rc| MockData
    fn_configs --> FnConfig
```

Based on it, `#[mock]` will generate following code for `Worker`:

```rust
struct WorkerMock  { mock_data: Rc<MockData> }
struct WorkerSetup { mock_data: Rc<MockData> }
impl WorkerMock {
    pub fn new() -> Self { Self { mock_data: Rc::new(Default::default()) } }
    pub fn setup(&self) -> WorkerSetup {
        WorkerSetup {
            mock_data: self.mock_data.clone()
        }
    }
}
```

while `MockData` and `FnConfig` will be shared structures used by all mocks:

```rust
#[derive(Default)]
struct MockData {
    fn_configs: HashMap<&'static str, FnConfig>
}

struct FnConfig {
    return_values: HashMap<u64, ReturnValue>,   // oops - what is `ReturnValue`?
    calls_descriptions: Vec<String>
}
```

And here we run into major problem - what is `ReturnValue`? For `work` it is obvious - it is `i32`, but how can we tell `FnConfig` that it should store `i32`s?

One solution is to use generics and pass return value type to `FnConfig` as type parameter:

```rust
struct FnConfig<TReturnValue> {
    return_values: HashMap<u64, TReturnValue>,
    // ...
}
```

At first it may seem that generics were created exactly for such cases and this is reasonable solution, but it creates new problem - now `MockData` must also specify `TReturnValue`:

```rust
struct MockData<TReturnValue> {
    fn_configs: HashMap<&'static str, FnConfig<TReturnValue>>
}
```

and even worse - `WorkerMock`'s fields must specify it too:

```rust
struct WorkerMock {
    mock_data: Rc<MockData<i32>>
}
```

which means that each `Worker`'s method must have its own `mock_data` field with its return type. Here's what it would look like if `Worker` also had some `fn rest(&self) -> String` method:

```rust
struct WorkerMock {
    work_data: Rc<MockData<i32>>,
    rest_data: Rc<MockData<String>>
}
```

At first glance it may not seem so bad - just extra line, easy work for code generator, right? But this approach breaks as soon as mocked trait itself uses generics. Consider following example:

```rust
#[mock]
trait Trait {
    fn generic<T>(&self, t: T) -> T;
}
```

and here's what `Trait`'s mock would look like:

```rust
struct TraitMock {
    generic_data: Rc<MockData<T>>   // error - what is `T` in this context?
}
```

That's main downside of generic `FnConfig` - if mocked method has generic parameters, mock struct must declare them too:

```rust
struct TraitMock<T> {
    generic_data: Rc<MockData<T>>   // use `T` from struct's definition
}
```

This leads to two big problems.

1. What if two methods have generic parameters with same name? For example, `fn first<T>(&self, t: T)` and `fn second<T>(&self, t: T)`. We can't store both `T`s in `TraitMock` without somehow disambiguating them.
   ```rust
   struct TraitMock<first_T, second_T> {
       first_data:  Rc<MockData<first_T>>,
       second_data: Rc<MockData<second_T>>,
   }
   ```
2. Mock's definition would be cluttered with generic parameters of all its methods. This also means that these parameters are fixed when mock is created, so methods can't be called with other types later.
   ```rust
   let impl_ref: &TraitImpl = todo!();  // some real implementation
   impl_ref.generic(1);     // OK
   impl_ref.generic("str"); // OK

   let trait_mock = TraitMock::<i32>::new();
   trait_mock.generic(1);       // OK
   trait_mock.generic("str");   // Error: expected `i32`
   ```
   This reveals another problem - how to tell compiler that `T` in `TraitMock` is same as `T` in `Trait::generic`?
   ```rust
   impl<T> Trait for TraitMock<T> {
       fn generic<T>(&self, t: T) -> T; // Error: duplicate `T` definition
   }
   ```

This means that we cannot pass method's return type to its `FnConfig` as generic parameter. Fortunately, there is, as usual, `unsafe` solution - we can box return value and store it as trait object.

```rust
trait ReturnValue<'a> {}
impl<'a, T: 'a> ReturnValue<'a> for T {}
struct FnConfig {
    return_values: HashMap<u64, Box<dyn ReturnValue>>
}
```

And then to get configured return value we just cast box to actual return value type:

```rust
// inside `WorkerMock::work`
let boxed_return_value: Box<dyn ReturnValue> = self.mock_data["work"].remove(args_hash);
let raw_return_value = Box::into_raw(boxed_return_value) as *mut i32;
let return_value: Box<i32> = unsafe { Box::from_raw(raw_return_value) };
return *return_value;
```

Although it uses `unsafe` to cast box to another type, this usage is safe: the `i32` in `return_value: Box<i32>` is not written by hand - code generator extracts this type from function's syntax and writes it, so it will always use correct type.

## Summary

This completes basic mocking mechanism that can handle very simple mocking scenarios. However, to be useful in real Rust applications, it would still need to support:

1. Reference argument and return value types.

   ```rust
   #[mock]
   trait Worker { fn work(&self, v: &i32) -> i32; }
   // Arrange
   let mock = WorkerMock::new();
   let vs = [1, 1];
   mock.setup()
       .work(&vs[0]).returns(10)  // comparison by reference, not by value
       .work(&vs[1]).returns(20);
   // Act
   let first  = mock.work(&vs[0]);
   let second = mock.work(&vs[1]);
   // Assert
   assert_eq!(first,  10);
   assert_eq!(second, 20);
   ```

2. Generics.

   ```rust
   // this should be mockable too
   #[mock]
   trait Worker<T> {
       fn work<U>(&self, u: U) -> T;
   }
   ```

3. Flexible arguments matching.

   ```rust
   mock.setup()
       .work(Arg::is(|x| x > 5)).returns(1)     // custom predicate
       .work(Arg::not_eq(2)    ).returns(2)     // not equal check
       .work(Arg::Any          ).returns(3);    // any argument passes
   ```

4. Return value factories.

   ```rust
   #[mock]
   trait Worker { fn work(&self, v: i32) -> i32; }

   // Arrange
   let mock = WorkerMock::new();
   mock.setup()
       .work(1).returns(1)                  // one-time return value
       .work(2).returns_with(|x| x + 1)     // factory that receives references to actual arguments
       .work(3).returns_many([3, 4, 5]);    // set several one-time return values in one call
   ```

5. Async/unsafe/other function modifiers.
6. Descriptive error messages.

There is also list of features that would be nice to have:

1. Static functions mocking.
2. Call order validation.
3. Base implementation usage.

Writing about all these points would make this post about three times longer, and I think it is already long enough, but I'm happy to answer any questions about them!

## Conclusion

Procedural macros are very powerful feature that can automate generation of very complex infrastructure, such as one required for mocking. And though mocking infrastructure for Rust can be built with code generation, I think reflection would give more elegant solution - code generation always felt a bit clumsy to me, because it exists only to explain more things to compiler, while with reflection, in theory, you can talk straight to compiler without generating intermediate code.

Good news is that reflection in Rust is being actively worked on! You can follow its progress [here](https://github.com/rust-lang/rust/issues/146922). I'm even thinking about making `automock` v2.0.0 that relies mostly on type info provided by reflection instead of parsing source code with macros.

That's it for today, hope this post showed how mocking - tool that we use every day - may work under the hood!
