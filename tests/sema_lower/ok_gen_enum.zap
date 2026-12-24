enum Res[T]:
    Ok(T v)
    Err(str e)
def main():
    Res[int64] r = Res[int64].Ok(1)
    match r:
        case Res.Ok(v):
            print(v)
        case Res.Err(e):
            print(e)
