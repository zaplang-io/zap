//! The host-only checks pin the codec ABI, exception edges and name resolution.

use zapc_ir::{lower_module, Func, Inst, Module, Ty};
use zapc_syntax::parser::parse_str;

#[track_caller]
fn lower(src: &str) -> Module {
    let (ast, parse, lex) = parse_str(src);
    assert!(parse.is_empty() && lex.is_empty(), "{parse:?} {lex:?}");
    let type_errors = zapc_sema::check(&ast);
    assert!(type_errors.is_empty(), "{type_errors:?}");
    let (module, lower_errors) = lower_module(&ast);
    assert!(lower_errors.is_empty(), "{lower_errors:?}");
    module
}

fn expect_invokes(f: &Func, symbol: &str, arity: usize) -> Vec<Ty> {
    f.blocks
        .iter()
        .flat_map(|b| &b.insts)
        .filter_map(|i| match i {
            Inst::Invoke {
                dest: Some(dest),
                func,
                args,
                ..
            } if func == symbol => {
                assert_eq!(args.len(), arity, "ABI arity for {symbol}");
                Some(f.value_ty(*dest))
            }
            Inst::Call { func, .. } if func == symbol => panic!("{symbol} lost its unwind edge"),
            _ => None,
        })
        .collect()
}

#[test]
fn hex_entry_points_share_runtime_abi_and_keep_exception_edges() {
    let module = lower(
        r#"def main():
    auto data = b"x6162y"
    auto window = data.view(1, 5)
    try:
        str a = hex.encode(data=window, sep=":", bytes_per_sep=2)
        str b = crypto.hex(bytearray(b"abc"), b":", -2)
        str c = data.hex()
        str d = bytearray(data).hex(bytes_per_sep=-2, sep=":")
        str e = window.hex(bytes_per_sep=2, sep=":")
        bytes f = hex.decode(window)
        bytes g = crypto.unhex(bytearray(b"61"))
        bytes h = bytes.fromhex("61 62")
        bytearray i = bytearray.fromhex("61 62")
    except ValueError:
        pass
"#,
    );
    let main = module.funcs.iter().find(|f| f.name == "main").unwrap();
    assert_eq!(expect_invokes(main, "zap_hex_encode", 7), vec![Ty::Ptr; 5]);
    assert_eq!(
        expect_invokes(main, "zap_hex_decode", 4),
        vec![Ty::Bytes; 2]
    );
    assert_eq!(
        expect_invokes(main, "zap_bytes_fromhex", 2),
        [Ty::Bytes, Ty::ByteArray]
    );
}

#[test]
fn lexical_bindings_win_over_builtin_fromhex() {
    let module = lower(
        r#"struct Reader:
    int64 offset
    def fromhex(self, int64 value) -> int64:
        return self.offset + value

struct bytearray:
    def fromhex(int64 value) -> int64:
        return value + 1

def main():
    auto bytes = Reader(offset=5)
    assert bytes.fromhex(7) == 12
    assert bytearray.fromhex(7) == 8
"#,
    );
    let main = module.funcs.iter().find(|f| f.name == "main").unwrap();
    assert!(expect_invokes(main, "zap_bytes_fromhex", 2).is_empty());
    // The program's `struct bytearray` shadows the built-in (#2458), so its
    // associated function is the renamed `__zr_bytearray__fromhex`.
    for symbol in ["Reader__fromhex", "__zr_bytearray__fromhex"] {
        assert!(
            main.blocks.iter().flat_map(|b| &b.insts).any(|i| matches!(
                i, Inst::Call { func, .. } | Inst::Invoke { func, .. } if func == symbol
            )),
            "missing call to {symbol}"
        );
    }
}
