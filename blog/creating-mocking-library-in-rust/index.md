# Creating mocking library in Rust

Recently I published [`automock`](https://crates.io/crates/automock) - crate for creating mocks in Rust, and today I want to tell how I made it. This is not an attempt to advertise its usage (if anything, the less people use it the less time I will need to spend on its maintenance :P), I just thought that some problems that I encountered and their solutions might be interesting enough to share.

Here's an example of how it can be used to give you sense of what we will attempt to create.  
In this example we have some implementation of `Worker.work` contract that uses internal method `WorkerImpl.work_core`.

```rust
trait Worker {
    fn work(&self) -> i32;
}

#[mock]
struct WorkerImpl;

#[mock]
impl WorkerImpl {
    fn work_core(&self) -> i32 { 1 }
}

#[mock]
impl Worker for WorkerImpl {
    pub fn work(&self) -> i32 {
        return self.work_core() + 10;
    }
}
```

We want to test only how `Worker.work` without caring what `WorkerImpl.work_core` does, and for that we mock only `work_core` behavior while using `work`'s base implementation.

```rust
// Test for `WorkerImpl.work()`
// Arrange
let mut worker = WorkerImpl::new();
worker.setup()
    .work_core().returns(2);         // mock `WorkerImpl.work_core` behavior
    .as_Worker().work().call_base(); // use `WorkerImpl`'s base implementation of `Worker.work`

// Act
let result = worker.work();

// Assert
assert_eq!(result, 2 + 10);
worker.verify_calls();               // verify that `Worker.work_core` was called
```

(one of reasons why I decided to create another mocking library was that no existing library had base implementation calling feature)

More specifically, we will try to create library that can mock traits, structs and static functions (both associated and standalone).

## Table of Contents

## How to mock something in Rust

Various languages use differnet methods to mock logic code. In C# or Java libraries use dynamic proxy generation, that allows you to create implementation of contract and its instance completely through code. If it worked in Rust, it would've looked something like this (assuming same `Worker` trait example):

```rust
fn use_worker(worker: &Worker) -> i32 {
  return worker.work() + 1;
}

// Arrange
let worker = Substitute.For<Worker>();  // one of impossible parts - you cannot
worker.setup().work().returns(42);      // pass trait as generic argument

// Act
let result = use_worker(&worker);

// Assert
assert_eq!(result, 42 + 1);
worker.received().work(1.time());
```

JavaScript and Python go other the other way - due to their duck-typing nature, they can just replace functions on objects like they're just fields. If it worker in Rust, it would've looked something like this:

```rust
struct WorkerImpl;  // some real `Worker` implementation
impl Worker for WorkerImpl {
    fn work(&self) -> i32 {
        return 2;
    }
}

// Arrange
let mut worker = WorkerImpl::new();
worker.work = |&self| { // "mock" function
    return 42;
};

// Act
let result = use_worker(&worker);

// Assert
assert_eq!(result, 42 + 1);
```

Both these approaches rely on managed runtime. C#/Java use it to dynamically create proxy classes - temporary mock implementations of some contract. JavaScript/Python use it to simply replace references to functions. But since Rust doesn't have any kind of runtime, we will need to use different approach - compile-time code substitution.

The idea is simple - we will use slightly different code when we compile our code for tests and for everything else. It looks roughly something like this:

```rust
// some real `Worker` implementation that's cut out from test code
#[cfg(not(test))]
struct WorkerImpl;
#[cfg(not(test))]
impl WorkerImpl {
    pub fn new() -> Self { Self }
}
#[cfg(not(test))]
impl Worker for WorkerImpl {
    fn work(&self) -> i32 {
        return 2;
    }
}

// mockable `Worker` implementation that exists only in test code
#[cfg(test)]
struct WorkerImpl {
    pub return_value: i32,
    pub was_called: bool
}
#[cfg(test)]
impl WorkerImpl {
    pub fn new() -> Self {
        return Self {
            return_value: 0,
            was_called: false
        };
    }
}
#[cfg(test)]
impl Worker for WorkerImpl {
    fn work(&self) -> i32 {
        self.was_called = true;
        return self.return_value;
    }
}

// Arrange
let mut worker = WorkerImpl::new();
worker.return_value = 42;

// Act
let result = use_worker(&worker);

// Assert
assert_eq!(result, 42 + 1);
assert!(worker.was_called);
```

As you can see, it requires quite a lot of boilerplate, which should have same signature as source code, because our mockable `WorkerImpl` will be used everywhere in code, even in places that we don't test. And that's one of the main goals of mocking library - accurate boilerplate creation.

Best way to generate this boilerplate is using [procedural macros](https://doc.rust-lang.org/reference/procedural-macros.html). The way it works is we give it the syntax of what we want to mock and it returns syntax of mockable version of that code. Basically, it reads this:

```rust
struct WorkerImpl;
impl WorkerImpl {
    pub fn new() -> Self { Self }
}
impl Worker for WorkerImpl {
    fn work(&self) -> i32 {
        return 2;
    }
}
```

and creates mockable, boilerplate version of it.

Now, let's talk about how it should look like from user's perspective.

## API Design

I want mocks creation to be as simple and uninvasive as possible. User must apply minimal changes to source code in order to make it mockable. This is why we will aim to use only single `#[mock]` procedural macro attribute that makes everything it applies to (struct, trait, `impl` block, function) mockable, like this:

```rust
#[mock]
trait Worker { fn work(&self) -> i32; }
#[mock]
fn another_work() -> i32 { 1 }
#[mock]
struct WorkerImpl { value: i32 }
```

There are few more features that our mock library should have. I'll list ones that we will discuss in this post, because they were hardest to support.

1. Specify behavior for each set of arguments.  
  Example:
  ```rust
  #[mock]
  fn work(v: i32) -> i32 { v + 1 }

  // Arrange
  work::setup(1).returns(10)    // `work` should return 10 when called with 1
       .setup(2).returns(20);   // and 20 when called with 2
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
  work::setup::<i32>(10  ).returns("ten".to_owned())                // ability to specify behavior for each
       .setup::<f32>(10.0).returns("ten with a dot".to_owned());    // set of generic arguments separately
  ```