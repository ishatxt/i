# Milestone 2: lists, data groups, and scoped memory blocks

# 1. Dynamic Lists
nums = [10, 20, 30]
nums.add(40)
say nums[0]
say nums.len

repeat item in nums:
    say item

last = nums.pop()
say last
say nums.len

# 2. Custom Data Groups (Structs, named args in any order)
group Player:
    name: str
    hp: int32
    speed: float64

hero = Player(speed: 5.5, name: "Alex", hp: 100)
hero.hp -= 10
say "{hero.name} has {hero.hp} HP"

# 3. Scoped Low-Level Memory (auto-freed at end of block)
memory 1024 bytes as box:
    box[0] = 255
    box[1] = 42
    say box[0]
    say box[1]
