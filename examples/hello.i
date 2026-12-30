# Welcome to I v2.0.0
name = "Alex"
score: int32 = 42

to greet(person: str, pts: int32) needs io:
    say "Hello, {person}! Score: {pts}"

greet(name, score)

if score >= 40:
    say "Great start!"
else if score >= 20:
    say "Keep going!"
else:
    say "Try again!"

repeat 3 times:
    say "Go!"
