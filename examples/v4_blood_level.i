# I Programming Language v4.0.0 — Blood-Level Systems Showcase
# Demonstrates @derive(eq, show, json), parallel/task, effect mocking, and stdlib utilities.

@derive(eq, show, json)
group User:
    name: str
    age: int64

to save_score(path: str, score: int64) needs files:
    write_file(path, to_str(score))

to greet_user(name: str) needs io:
    say "Hello, {name}!"

to sum_range(limit: int64) -> int64:
    total: int64 = 0
    repeat i from 1 to limit:
        total += i
    give total

# 1. Compile-time @derive(eq, show, json)
u1 = User(name: "Ada", age: 20)
u2 = User(name: "Ada", age: 20)
u3 = User(name: "Grace", age: 25)
if u1 == u2 and u1 != u3:
    say "Derived equality works!"
say "Show: {u1}"
payload = to_json(u1)
say "JSON: {payload}"

# 2. Structured concurrency (parallel & task)
parallel:
    task left = sum_range(100)
    task right = sum_range(50)
say "Parallel total: {left + right}"

# 3. Batteries-included stdlib (strings, glob pattern, JSON extraction)
raw = "  alpha,beta,gamma  "
clean = trim(raw)
updated = replace(clean, "beta", "BETA")
parts = split(updated, ",")
say "Split ({parts.len}): {parts[0]} | {parts[1]} | {parts[2]}"
say "Starts alpha: {starts_with(clean, "alpha")}, Ends gamma: {ends_with(clean, "gamma")}"
say "Pattern match: {match_pattern("v4.0.0-release", "^v4.*release$")}"
extracted = json_get(payload, "name") or "unknown"
say "JSON name: {extracted}"

# 4. Built-in tests with deterministic in-memory effect mocking
test "effect mocks isolate disk and terminal io":
    with mock files:
        save_score("score.txt", 42)
        expect file_exists("score.txt")
        expect read_file("score.txt") == "42"
    with mock io:
        greet_user("Ada")
        expect contains(mock_output(), "Hello, Ada!")

test "derive and stdlib checks":
    a = User(name: "Linus", age: 30)
    b = User(name: "Linus", age: 30)
    expect a == b
    expect to_str(a) == "User(name: Linus, age: 30)"
    js = to_json(a)
    expect (json_get(js, "name") or "") == "Linus"
    expect (json_get(js, "age") or "") == "30"
    expect (json_get("not json", "name") or "err") == "err"
    expect match_pattern("hello_world.i", "^hello?world.*$")
    expect trim("  ok  ") == "ok"
    expect replace("a-b-a", "a", "x") == "x-b-x"
    items = split("one,two,three", ",")
    expect items.len == 3
    expect items[1] == "two"
