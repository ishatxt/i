# I Programming Language v5.0.0 — Road to Blood Showcase

choice Status:
    Idle
    Loading(percent: int64)
    Failed(reason: str)

choice Direction:
    North
    South

to describe_status(s: Status) -> str:
    match s:
        Idle -> give "Waiting..."
        Loading(p) ->
            give "Loading: {p}%"
        Failed(msg) ->
            give "Error: {msg}"

to describe_dir(d: Direction) -> str:
    match d:
        North -> give "up"
        South -> give "down"

to withdraw(balance: int64, amount: int64) -> int64:
    require amount > 0
    require balance >= amount
    ensure result >= 0
    give balance - amount

s1 = Status.Idle
s2 = Status.Loading(percent: 75)
s3 = Status.Failed(reason: "timeout")

say describe_status(s1)
say describe_status(s2)
say describe_status(s3)
say "Direction: {describe_dir(Direction.North)}"

new_bal = withdraw(100, 35)
say "Balance after withdraw: {new_bal}"

test "choice matching and contracts":
    expect describe_status(Status.Idle) == "Waiting..."
    expect describe_status(Status.Loading(percent: 50)) == "Loading: 50%"
    expect describe_status(Status.Failed(reason: "oops")) == "Error: oops"
    expect describe_dir(Direction.South) == "down"
    expect withdraw(200, 75) == 125

fuzz "withdraw never returns negative" with bal: int64, amt: int64:
    if bal >= 0 and amt > 0 and bal >= amt:
        expect withdraw(bal, amt) >= 0
