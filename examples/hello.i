# Welcome to I v0.2
name = "Alex"
score: int32 = 42

define greet(person: str, pts: int32):
    say "Hello, {person}! Current score: {pts}"

greet(name, score)
