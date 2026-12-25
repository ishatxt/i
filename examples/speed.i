# Fast integer sum benchmark
total: int64 = 0

for i in 1..=10000:
    total += i

say "Sum 1..=10000 = {total}"
