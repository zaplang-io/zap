# #1799 — `yaml.load` shares the JSON tokenizer (it converts the YAML source to
# JSON text and drives the same cursor through the prelude DOM builders). So the
# same traced-source fix must hold for YAML: the (temporary) converted-JSON
# source must stay reachable and valid across any moving collection during the
# parse. We fragment the heap, load a block mapping with a nested string
# sequence, force collections around it, and read the decoded scalars back.

def churn(int64 n):
    for i in range(0, n):
        auto s = "yaml-churn-yaml-churn" + str(i)
        auto t = [s, s]


def main():
    churn(60000)
    auto v = yaml.load("name: service\nitems:\n  - alpha\n  - beta\n  - gamma\n")
    gc.collect()
    churn(60000)
    gc.collect()
    match v:
        case JsonValue.Object(m):
            match m["name"]:
                case JsonValue.Str(s):
                    print(s)
                case _:
                    print("?")
            match m["items"]:
                case JsonValue.Array(xs):
                    print(len(xs))
                    match xs[1]:
                        case JsonValue.Str(s):
                            print(s)
                        case _:
                            print("?")
                case _:
                    print("?")
        case _:
            print("notobject")
