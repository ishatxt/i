# I Programming Language v2.0.0 (AI-Era Edition) Showcase
# Demonstrates: typed effects (needs), checked errors (can fail / fail / try / or),
# lifetime-free ownership (move), built-in tests, and property fuzzing.

# Pure math function (no effects allowed or required)
to clamp_int(n: int64, lo: int64, hi: int64) -> int64:
    if n < lo:
        give lo
    if n > hi:
        give hi
    give n

# Pure function using checked error handling
to safe_divide(a: int64, b: int64) -> int64 can fail:
    if b == 0:
        fail "cannot divide by zero"
    give a / b

# Propagating errors with `try` inside another `can fail` function
to ratio_plus_one(a: int64, b: int64) -> int64 can fail:
    q = try safe_divide(a, b)
    give q + 1

# Explicit effect declaration for console output
to report(label: str, value_num: int64) needs io:
    say "{label}: {value_num}"

# Fallback handling with short-circuit `or`
fallback_res = safe_divide(10, 0) or -1
report("safe_divide(10, 0) or -1", fallback_res)

# Top-level `try` unwraps or exits cleanly on runtime error
good_res = try ratio_plus_one(100, 4)
report("try ratio_plus_one(100, 4)", good_res)

# Lifetime-free ownership transfer with `move`
scores = [10, 20, 30]
owned_scores = move scores
owned_scores.add(40)
report("owned_scores.len", owned_scores.len)

# Reassignment restores ownership of `scores`
scores = [99]
report("scores[0]", scores[0])

# Built-in unit tests (ignored by `i run` / `i build`, run with `i test`)
test "safe_divide works and falls back":
    res = try safe_divide(20, 4)
    expect res == 5
    fb = safe_divide(7, 0) or -99
    expect fb == -99

test "ratio_plus_one propagates success":
    ans = try ratio_plus_one(40, 8)
    expect ans == 6

test "clamp_int bounds values":
    expect clamp_int(-5, 0, 10) == 0
    expect clamp_int(5, 0, 10) == 5
    expect clamp_int(25, 0, 10) == 10

# Built-in property fuzzing (run with `i fuzz examples/v2_ai_era.i --runs 200`)
fuzz "clamp_int stays inside [0, 100]" with x: int64:
    c = clamp_int(x, 0, 100)
    expect c >= 0 and c <= 100

fuzz "safe_divide never crashes when using fallback" with a: int64, b: int64:
    r = safe_divide(a, b) or 0
    if b == 0:
        expect r == 0
    else:
        expect true
