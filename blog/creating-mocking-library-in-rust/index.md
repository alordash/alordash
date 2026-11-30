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