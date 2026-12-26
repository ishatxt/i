# Milestone 4: external C libraries (FFI), raw pointers, and memory interop
link "m"

external to sqrt(x: float64) -> float64
external to pow(base: float64, exp: float64) -> float64
external to puts(msg: str) -> int32
external to strlen(s: str) -> int64
external to memset(dest: ptr, val: int32, count: int64) -> ptr

# 1. C math library
root = sqrt(144.0)
power = pow(2.0, 10.0)
say "Square root from C math lib: {root}"
say "Power from C math lib: {power}"

# 2. Standard C string and output functions
msg = "Hello from C puts!"
puts(msg)
len = strlen(msg)
say "Length from C strlen: {len}"

# 3. Clean raw pointers
score: int64 = 42
p: ptr of int64 = address of score
say value at p
value at p = 99
say score
say p[0]

# 4. Passing a scoped memory block directly to C memset
memory 16 bytes as buf:
    memset(buf, 65, 16)
    say buf[0]
    say buf[15]
