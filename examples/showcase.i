# Full I v1.0.0 Showcase
use "math_utils.i"
link "m"

external to sqrt(x: float64) -> float64
external to memset(dest: ptr, val: int32, count: int64) -> ptr

const MAX_HP = 100

group Hero:
    name: str
    hp: int32
    power: float64

to clamp_hp(hp: int32) -> int32:
    if hp > MAX_HP:
        give MAX_HP
    else if hp < 0:
        give 0
    else:
        give hp

# Variables, hex/bin literals, casts, and sizeof
mask = 0xFF
flags = 0b1010
say "Mask: {mask}, Flags: {flags}"
say "int64 bytes: {sizeof(int64)}"

# Strings, stdlib conversions, and math helpers
greeting = "I " + "v1.0.0"
say "{greeting} (len {greeting.len})"
parsed = to_int("42")
say "Double 42 = {double(parsed)}"
say "abs(-9) = {abs(-9)}, min = {min(7, 3)}, max = {max(7, 3)}"
say "sqrt(81) = {sqrt(81.0)}"

# Groups, lists, and loops with break/continue
hero = Hero(power: 9.5, name: "Nova", hp: clamp_hp(125))
say "{hero.name}: {hero.hp} HP"

scores = [10, 20, 30]
scores.add(40)
sum = 0
n = 0
while n < scores.len:
    val = scores[n]
    n += 1
    if val == 20:
        continue
    if val == 40:
        break
    sum += val
say "Filtered sum: {sum}"

# Short-circuit boolean logic
if false and (1 / 0 == 0):
    say "Unreachable"
else:
    say "Short-circuit OK"

# Raw pointers and auto-cleaned memory blocks
counter: int64 = 7
cp: ptr of int64 = address of counter
value at cp = 77
say "Pointer updated counter: {counter}"

memory 8 bytes as raw:
    memset(raw, 90, 8)
    say "Byte[0]: {raw[0]}"
