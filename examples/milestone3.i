# Milestone 3: multi-file imports, user input, and file I/O
use "math_utils.i"

# 1. User Input
name = ask "What is your name? "
say "Welcome, {name}!"

# 2. Multi-File Imports
d = double(21)
sq = square(9)
say "Double is: {d}"
say "Square is: {sq}"

# 3. File Reading & Writing
tmp_path = "/tmp/i_milestone3.txt"
write_file(tmp_path, "Saved by I at native speed!")
content = read_file(tmp_path)
say content
