# Creating mocking library in Rust

I was working on one of my pet projects the other day and I decided to write some unit tests. I had a struct that looked something like this:

```rust
impl WorkerImpl {
    fn work_core(&self) {
        return 1;
    }
}

impl Worker for WorkerImpl {
    pub fn work(&self) -> i32 {
        return self.work_core() + 2;
    }
}
```

`work_core` was some business logic function that's closed enough to be moved to separate method, but too specific to `WorkerImpl` to be moved to some other struct. I decided to write two separate unit-tests: one for `work_core` and one for `work`. `work_core`'s test should just check that function returns `1`, and `work`'s should just check that it returns whatever `work_core` returns + 2.

I started searching for Rust crate that would allow me configure `WorkerImpl` for these two tests, but, unfortunately, I found out that there are no crates that can do it. I checked [`mockall`](https://crates.io/crates/mockall), [`mockito`](https://crates.io/crates/mockito), [`faux`](https://crates.io/crates/faux) and many other less known crates; none of them had required functionality.

However, I really did not want to turn two simple and sleek unit-tests

```rust
// `work_core` test
// Act
let result = WorkerImpl.work_core();
// Assert
assert_eq!(result, 1);

// `work` test
// Arrange
let worker = WorkerImpl;
let work_core_result = 10;
worker.setup().work_core().returns(work_core_result);

// Act
let result = worker.work();

// Assert
assert_eq!(result, work_core_result + 2);
worker.verify_calls();  // check that `WorkerImpl.work` was called
```

into one test that checks both `work` and `work_core` and looks more integrational than unit:

```rust
// `work` + `work_core` test
// Act
let result = WorkerImpl.work();

// Act
assert_eq!(result, 3);
```

I don't like such tests for few reasons, which I described in [`Why mock`](../why-mock) post. So, I thought why not try to write mocking library myself? After all, it's a pet project and I have no deadlines, why not switch focus to something different? Besides, I always wondered how such libraries work under the hood. And so I started working on custom mocking library.

This is backstory of how I created [`automock`](https://crates.io/crates/automock) - crate for mocking that has all features that I missed to write good unit-tests in Rust. You can read about what it can and can't do in its documentation, but here we're going to focus on how it was created and why it can and can't do some things.

## Table of Contents

## What is mocking exactly?

Before we start creating library for mocking, first we need to understand what does "mock" mean from technical point of view. Abstractly we all know what mocks do - they take some interface/contract and create lightweight and highly-configurable object that supports these contracts. Like in example in the beginning, we have some `Worker` contract and some code that uses this contract:

```rust
trait Worker { fn work(&self) -> i32; }
fn use_worker(worker: &dyn Worker) -> i32 {
    return worker.work() + 1;
}
```

To test `use_worker` function we create mock of `Worker` and pass it to function:

```rust
// Arrange
let mut worker = WorkerMock::new();
let work_result = 10;
worker.setup().work().returns(work_result); // mock configuration

// Act
let result = use_worker(&worker);

// Assert
assert_eq!(result, work_result + 1);
worker.verify_calls();
```

This example shows how mocking library's API should roughly look like. Here I decided to perform mock configuration as a chain of fluent function calls, but in some libraries and languages this is done using callbacks (in our example it would look like `worker.setup(|x| x.work().returns(work_result))`). There is no single correct design, it is just a matter of taste.

Looking closely at this example, we can see new struct - `WorkerMock` - that demonstrates three functions: `WorkerMock::new()`, `WorkerMock.setup()` and `WorkerMock.verify_calls()`. They represent some of main functions of mock objects - ability to create them, to configure their behavior and to verify that they were indeed called the way that we expect, respectively. Mocks have another function (perhaps most important one) - they should implement some interface, so, obviously, there should be some `impl Worker for WorkerMock`. There is also special struct `WorkerMockSetup` that's returned from `WorkerMock::setup()`. It is needed to separate calling of actual `IWorker.work()` implementation from process of its configuration. All-in-all, our `Worker`'s mock structure looks roughly like this:

```rust
struct WorkerMock {
    mock_data: Rc<MockData> // `MockData` is some shared state that is used during mock
}                           // configuration and contract's functions execution

impl WorkerMock {
    pub fn new() -> Self {
        return Self {
            mock_data: Rc::new(MockData::new())
        };
    }

    pub fn setup(&self) -> WorkerMockSetup {
        WorkerMockSetup {
            mock_data: self.mock_data.clone()
        }
    }

    pub fn verify_calls(&self) {
        mock_data.verify("IWorker.work");   // some magic function that checks that
                                            // `IWorker.work` was actually called
    }
}

impl IWorker for WorkerMock {
    pub fn work(&self) {
        let result = mock_data.get_result_for("IWorker.work");
        return result;
    }
}

// skip `WorkerMockSetup` for now, we will return to it later
```

