# 100,000,000-iteration numeric benchmark proving native -O3 LLVM speed
const LIMIT = 100_000_000
total: int64 = 0

repeat i from 1 to LIMIT:
    total += i

say "Sum 1..100000000 = {total}"
