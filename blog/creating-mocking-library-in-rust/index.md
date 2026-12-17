# Creating mocking library in Rust

Recently I published [`automock`](https://crates.io/crates/automock) - crate for creating mocks in Rust, and today I want to tell how I made it. This is not an attempt to advertise it (if anything, the less people use it the less time I will need to spend on its maintenance :P), I just thought that some problems that I encountered and their solutions might be interesting enough to share.

Here's an example of how this crate can be used to give you sense of what we will attempt to create. Here's some mockable contract:

```rust
#[mock] // the magic
trait Worker {
    fn work(&self, v: i32) -> i32;
}

fn use_worker(worker: &Worker, v: i32) -> i32 {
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
worker.verify_calls(); // verify that `Worker.work` was called
```

Although `automock` is capable of mocking traits, structures and static associated or standalone functions, in this post I will mostly focus on traits mocking and tell about few nuances that arise when you try to mock a structure or static function. I also won't dive into code generation, because it is rather routinne work - in this case, as in most, you first come up with what the final result should be and then just write code-gen procedural macros that transforms source syntax into target.

## Table of Contents

## How to mock something in Rust

Various languages use differnet methods to mock logic code. In C# or Java libraries use dynamic proxy generation, that allows you to create implementation of contract and its instance completely through code. It works using [reflection](https://en.wikipedia.org/wiki/Reflective_programming) - mechanism that allows you to inspect and modify semantic model of code.

It is different from [procedural macroses](https://doc.rust-lang.org/reference/procedural-macros.html) - they work with code's syntax, not semantics. Given some `struct SomeStruct { field: Foo }`, the semantics model can answer questions like "does `SomeStruct` implement `SomeTrait`?" or "what is the size of `SomeStruct`?", while syntax model knows only its name, name of fields and _names_ of types used in fields - it has no idea what exactly `Foo` in `field: Foo` is (is it a field? an enum? type alias?). To put it short, semantics model contains information about all of crate's code, while syntax models only about a piece of code that was fed to them.

If it worked in Rust, it would've looked something like this (assuming same `Worker` trait example):

```rust
fn use_worker(worker: &Worker, v: i32) -> i32 {
  return worker.work(v) + 1;
}

// Arrange
let worker = Substitute.For<Worker>();  // one of impossible parts - you cannot
worker.setup().work(1).returns(10);      // pass trait as generic argument

// Act
let result = use_worker(&worker);

// Assert
assert_eq!(result, 10 + 1);
worker.received().work(1, 1.time());
```

JavaScript and Python go other the other way - due to their duck-typing nature, they can just replace functions on objects like they're just fields. If it worked in Rust, it would've looked something like this:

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

Both these approaches rely on managed runtime. C#/Java use it to dynamically create proxy classes - temporary mock implementations of some contract. JavaScript/Python use it to simply replace references to functions. But since Rust doesn't have any kind of runtime, we will need to use different approach - compile-time code substitution.

The idea is simple - we will use slightly different code when we compile our code for tests and for everything else. It looks roughly something like this:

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
    fn work(&self) -> i32 {
        self.was_called = true;
        return self.return_value;
    }
}

// Arrange
let mut worker = WorkerMock::new();
worker.return_value = 42;

// Act
let result = use_worker(&worker);

// Assert
assert_eq!(result, 42 + 1);
assert!(worker.was_called);
```

As you can see, it requires quite a lot of boilerplate. Also there is no guarantee that the version written by human for tests doesn't have bugs, so ideally you would need tests for the mocks themselves, which is just nonsense. And that's one of the main goals of library for mocking - accurate boilerplate creation.

Best way to generate this boilerplate is using procedural macros. The way it works is we give it the syntax of what we want to mock and it returns syntax of mockable version of that code. Basically, it just reads trait's definition and creates mockable, boilerplate version of it. This is one of simplest parts of library for mocking, you just look at some `trait Trait { fn work(&self) -> i32; }`, replace `trait` with `struct`, append `Mock` to its name so you get `TraitMock`, and then just generate `impl` block that adds body to trait's function:

```rust
impl Trait for TraitMock {
    fn work(&self) {
        self.was_called = true;
        return self.return_value;
    }
}
```

All of it is usually done using [`syn`](https://docs.rs/syn) and [`proc-macro2`](https://docs.rs/proc-macro2) crates. You can check their documentation if you want to get more familiar with AST processing in Rust.

Now, let's talk about what our library for mocking should look like from user's perspective.

## API

I wanted mocks creation to be as simple and uninvasive as possible. User must apply minimal changes to source code in order to make it mockable. This is why we will aim to use only single `#[mock]` procedural macro attribute that makes everything it applies to (struct, trait, `impl` block, function) mockable, like this:

```rust
#[mock] // creates `WorkerMock`
trait Worker { fn work(&self, v: i32) -> i32; }
```

To control mock's behavior I propose following syntax:

```rust
let mut worker = WorkerMock::new();
worker.setup()  // separate function to separate `worker.work()` and `worker.setup().work()`
      .work(1).returns(2);
```

Basically we call `setup` function once and it returns some special type that allows us to configure our mock in a fluent-API style.

Now let's talk how all of it must work under the hood.

## Mock's Infrastructure

Mock object must implement trait that it mocks. Inside trait's methods we should check match argument values with predefined return values. This is done by `arguments -> return value` map, which I will call `FnConfig`. We must store it for each mock's method separately. This gives us three-layer map `function name -> arguments -> return value`, which roughly looks something like this:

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

Each argument contributes to `args_hash`. If `work` had also v2 and v3 args, then we would simply add them to hash as well: `v2.hash(&mut s)` and `v3.hash(&mut s)`. Of course this approach is not the best - it requires all arguments to implement `Hash` and does not allow to use custom predicates to match arguments, but for now it is enough, we will improve it later.

Behavior is configured via `setup()` function. For `worker.work(...)` to be different from `worker.setup().work(...)` we need to create special `WorkerSetup` struct and return it by `setup()`:

```rust
let mut worker: WorkerMock = WorkerMock::new();
let mut worker_setup: WorkerSetup = worker.setup();
worker_setup.work(1).returns(2);
```

This `WorkerSetup` must edit same `mock_data` that is used by our `WorkerMock` instance. To share `mock_data` we can store it in reference counted pointer [`Rc`](https://doc.rust-lang.org/std/rc/struct.Rc.html), then creation of setup struct becomes very simple:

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

We also need to store information about performed calls to show meaningful error messages, for example when we receive unexpected call:

```rust
// Arrange
let mut worker = WorkerMock::new();
worker.setup().work(1).returns(2);

// Act
worker.work(2); // error! did not expect to receive `1` as argument
```

or when we expected mock to be called in some way that wasn't actually peformed:

```rust
// Arrange
let mut worker = WorkerMock::new();
worker.setup().work(1).returns(10)
              .work(2).returns(20);

// Act
work(1);

// Assert
work.verify_calls();    // error! mock should've been also called as `work.work(2)`,
                        // but only `work.work(1)` was received
```

This can be done by adding some `calls_descriptions: Vec<String>` field to `FnConfig`.

All together it gives us following mock data structure:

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

According to it, our `Worker`'s mock will produce following syntax:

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

while the `MockData` and `FnConfig` will be global structures used by all mocks:

```rust
#[derive(Default)]
struct MockData {
    map: HashMap<&'static str, FnConfig>
}

struct FnConfig {
    return_values: HashMap<u64, ReturnValue>,   // oops - what is `ReturnValue`?
    calls_descriptions: Vec<String>
}
```

And here we stumble on first major problem - what is `ReturnValue`? I mean, for `work` it is obvious - it is `i32`, but how can we tell `FnConfig` that it should store `i32`s?

One solution is to use generics and store return value type in `FnConfig`:

```rust
struct FnConfig<TReturnValue> {
    return_values: HashMap<u64, TReturnValue>,
    // ...
}
```

At first it may seem like generics where created exactly for such cases and this is sound and rational solution, but it introduces one new problem - `MockData` must also specify `TReturnValue` now:

```rust
struct MockData<TReturnValue> {
    map: HashMap:<&'static str, FnConfig<TReturnValue>>
}
```

and worse - even `WorkerMock`'s fields must also specify it:

```rust
struct WorkerMock {
    mock_data: Rc<MockData<i32>>
}
```

which means that each `Worker`'s method must have its own `mock_data` field with corresponding return value. Here's what it would look like if `Worker` also had some `fn rest(&self) -> String` method:

```rust
struct WorkerMock {
    work_data: Rc<MockData<i32>>,
    rest_data: Rc<MockData<String>>
}
```

At first glance it may not seem so horrible - just extra line, piece of cake for code generator, right? But this approach fails when we introduce the very technique that we used in the solution - generics. Consider following example:

```rust
#[mock]
trait Trait {
    fn generic<T>(&self, t: T) -> T;
}
```

and here's how `Trait`'s mock will look:

```rust
struct TraitMock {
    generic_data: Rc<MockData<T>>   // error - what is `T` in this context?
}
```

That's the crucial downside of storing generics in `FnConfig` - if mocked method contains generics, they will have to be put in mock object as well:

```rust
struct TraitMock<T> {
    generic_data: Rc<MockData<T>>   // use `T` from struct's definition
}
```

This leads to two big problems.

1. What if there are two methods with generics that have same names? like `fn first<T>(&self, t: T)` and `fn second<T>(&self, t: T)`. We won't be able to store both `T`s in `TraitMock` without somehow disambiguiating them.
   ```rust
   struct TraitMock<first_T, second_T> {
       first_data:  Rc<MockData<first_T>>,
       second_data: Rc<MockData<second_T>>,
   }
   ```
2. Mock's definition would be littered by all its methods generics. This would also mean that these methods generics will be defined upon mock creation and won't be able to use different types after that.
   ```rust
   let trait_ref: &dyn Trait = todo!();
   trait_ref.generic(1);        // OK
   trait_ref.generic("str");    // OK

   let trait_mock = TraitMock::<i32>::new();
   trait_mock.generic(1);       // OK
   trait_mock.generic("str");   // Error: expected `i32`
   ```
   This discloses another problem - how to tell that `T` in `TraitMock` is the same as `T` in `Trait::first`?
   ```rust
   impl<T> Trait for TraitMock<T> {
       fn generic<T>(&self, t: T) -> T; // Error: duplicate `T` definition
   }
   ```

This means that we cannot store method's return type in its `FnConfig`'s generics. Fortunately, there is often `unsafe` solution - we can just box return value and store it as dynamic object.

```rust
trait<'a> ReturnValue {}
impl<'a, T: 'a> ReturnValue for T {}
struct FnConfig {
    return_values: HashMap<u64, Box<dyn ReturnValue>>
}
```

And then to get configured return value we just downcast box to the actual return value type:

```rust
// inside `WorkerMock.work
let boxed_return_value: Box<dyn ReturnValue> = self.mock_data["work"].remove(args_hash);
let return_value: Box<i32> = unsafe { core::mem::transmute(boxed_return_value) };
return *return_value;
```

Although it uses `unsafe` to cast box to another type, this usage is safe: the `i32` in `return_value: Box<i32>` is not manually typed - code generator extracts this type from function's syntax and writes it, so it will always use correct type.

## Summary

This concludes basic mocking mechanism that is capable of handling very simple mocking scenarious. However, to be useful in real Rust applications, it would still need to support:

1. Reference argument and return value types (TODO add monstrosity example).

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
       .work(1).returns(1)                  // single time return value
       .work(2).returns_with(|x| x + 1)     // predicate factory that receives references to actual arguments
       .work(3).returns_many([3, 4, 5]);    // set multiple single time return values in one call
   ```

5. Async/unsafe/other function modifiers.
6. Descriptive error messages.

There is a also a least of features that would be nice to have:

1. Static functions mocking.
2. Call order validation.
3. Base implementation usage.

Writing about all these points would make this post about three times longer, and I think it is already long enough, but I'm open to answer any questions about them!

## Conclusion

Procedural macroses are very powerful feature that can automatize generation of very complex infrastructure, such as the one required for mocking. And though infrastructure required for mocking Rust code can be created using code generation, I think implementing it with reflection would result in a more elegant solution, code generation always felt a little bit clumsy to me. The sole reason of code generation is explaining more things to compiler, but with reflection, theoretically, you can talk straight to compiler without generating intermediate code pieces.

Good news is that reflection in Rust may be released in the following year! You can watch its progress [here](https://github.com/rust-lang/rust/issues/146922). I even think I will try to create `automock` v2.0.0 that uses reflection instead of code-gen.

That's it for today, hope this post revealed some of mysteries of how mocking - tool that we use every day - work under the hood!

# TODO

There are few more features that our mock library should have. I'll list ones that we will discuss in this post, because they were hardest to support.

1. Specify behavior for each set of arguments.  
   Example:

   ```rust
   #[mock]
   fn work(v: i32) -> i32 { v + 1 }

   // Arrange
   work::setup(1).returns(10)   // `work` should return 10 when called with 1
        .setup(2).returns(20);  // and 20 when called with 2
   ```

2. Flexible arguments matching.  
   Example:

   ```rust
   work::setup(Arg::is(|x| x > 10)).returns(100) // work should return 100 for all arguments bigger than 100
        .setup(Arg::not_eq(5)).returns(15)       // and 15 for all arguments not equal to 5
   ```

3. Support reference arguments.
   Example:

   ```rust
   #[mock]
   fn work(v: &i32) -> i32 { *v + 1 }

   // Arrange
   let v = 1;
   work::setup(Arg::ref_eq(&v)).returns(20); // work should return 20 for all references that point to `v`

   let error = work(&1); // expected `&v` reference, found some other reference
   ```

4. Generics.
   Example:

   ```rust
   fn work<T: ToString>(v: T) -> String { v.to_string() }

   // Arrange
   work::setup::<i32>(10  ).returns("ten".to_owned())               // ability to specify behavior for each
        .setup::<f32>(10.0).returns("ten with a dot".to_owned());   // set of generic arguments separately
   ```

5. Meaningful error messages.
   Example:
   ```rust
   // Arrange
   work::setup(1).returns(10)
        .setup(2).returns(20);

   // Act
   work(3); // should panic while specifying that it expected either 1 or 2
   ```

# NUANCES

1. `mock.verify_calls()` instead of doing it inside mock's Drop. This is needed to support mocking of functions that consume mock object (like `fn work(self)`).
2. `mock_data` map becomes four layered instead of three layers due to generics. Before: `fn name -> arguments -> return_value`, after: `fn name -> generics -> arguments -> return value`.
3. References break lifetime guarantees because `automock` assumes that everything inside `#[test]` methods has `static` lifetime because we assume that each test method represents some `main` function and since these tests are unit, nothing from one test should be used by any other test.

# NOT MENTIONED

1. Flexible arguments matching: `Arg::is(|x| x > 5)`, `Arg::not_eq(2)`, etc
2. Return value factories: `.returns_with(|x| x + 1)`, `.returns_many([1, 2, 3])`, etc
3. References
4. Generics
5. async/unsafe and other fn modifiers
6. static functions mocking
