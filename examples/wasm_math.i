# Pure math module suitable for WebAssembly:
#   i build examples/wasm_math.i --wasm -o wasm_math.wasm

to add(a: int64, b: int64) -> int64:
    give a + b

to mul(a: int64, b: int64) -> int64:
    give a * b

to square(x: int64) -> int64:
    give x * x

to factorial(n: int64) -> int64:
    if n <= 1:
        give 1
    acc: int64 = 1
    repeat i from 2 to n + 1:
        acc *= i
    give acc
