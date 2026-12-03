//! `os` module — lowering facet (ticket #97, D-0056).

use zapc_syntax::ast;

use super::support::{call_bool, call_ret, call_void, lower_args};
use super::ModuleLower;
use crate::ir::*;
use crate::lower::{err, gen_opt_some, optional_layout, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower { name: "os", lower };

/// Build a `(str, str)` tuple from two path getters over `path` (#1030, D-0219)
/// — the `process.run` aggregate path (intern + StructNew + FieldSet), so
/// codegen needs no path-specific handling. Neither getter raises.
fn build_path_pair(lowerer: &mut FnLower, path: Value, first: &str, second: &str) -> (Value, Ty) {
    let a = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::Call {
        dest: Some(a),
        func: first.to_string(),
        args: vec![path],
    });
    let b = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::Call {
        dest: Some(b),
        func: second.to_string(),
        args: vec![path],
    });
    let sid = lowerer
        .ctx
        .tuples
        .borrow_mut()
        .intern(vec![Ty::Ptr, Ty::Ptr]);
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 0,
        val: a,
    });
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 1,
        val: b,
    });
    (dest, Ty::Struct(sid))
}

fn lower_getenv(lowerer: &mut FnLower, args: &[ast::Arg]) -> Result<(Value, Ty), LowerError> {
    let (key, _) = lowerer.expr(&args[0].value)?;
    let (fallback, has_string_default) = match args.get(1) {
        Some(arg) if !matches!(arg.value, ast::Expr::None(_)) => {
            let (fallback, ty) = lowerer.expr(&arg.value)?;
            (fallback, ty == Ty::Ptr)
        }
        _ => {
            let fallback = lowerer.new_value(Ty::Ptr);
            lowerer.emit(Inst::NullConst { dest: fallback });
            (fallback, false)
        }
    };
    let (value, ty) = call_ret(lowerer, "zap_os_getenv", vec![key, fallback], Ty::Ptr, true);
    if has_string_default {
        return Ok((value, ty));
    }
    let sid = *lowerer
        .ctx
        .ids
        .get("Optional$str")
        .ok_or_else(|| err("os.getenv requires the Optional[str] instance"))?;
    let ty = Ty::Struct(sid);
    let opt = optional_layout(lowerer.ctx, ty)
        .filter(|opt| opt.niche)
        .ok_or_else(|| err("os.getenv requires the nullable Optional[str] layout"))?;
    Ok((gen_opt_some(lowerer, &opt, value), ty))
}

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    if method == "getenv" {
        return lower_getenv(lowerer, args).map(Some);
    }
    let mut a = lower_args(lowerer, args)?;
    if a.is_empty() && matches!(method, "listdir" | "scandir") {
        let current = lowerer.new_value(Ty::Ptr);
        lowerer.emit(Inst::StrConst {
            dest: current,
            bytes: vec![b'.'],
        });
        a.push(current);
    }
    Ok(Some(match method {
        "strerror" => call_ret(lowerer, "zap_os_strerror", a, Ty::Ptr, true),
        "hasenv" => call_bool(lowerer, "zap_os_hasenv", a),
        "unsetenv" => call_void(lowerer, "zap_os_unsetenv", a, true),
        "setenv" => call_void(lowerer, "zap_os_setenv", a, true),
        "putenv" => call_void(lowerer, "zap_os_putenv", a, true),
        "getpid" => call_ret(lowerer, "zap_os_getpid", a, Ty::I64, false),
        "getcwd" => call_ret(lowerer, "zap_os_getcwd", a, Ty::Ptr, true),
        "chdir" => call_void(lowerer, "zap_os_chdir", a, true),
        "mkdir" => {
            if a.len() == 1 {
                a.push(lowerer.iconst(Ty::I64, 0o777));
            }
            call_void(lowerer, "zap_os_mkdir", a, true)
        }
        "makedirs" => super::fs::lower_makedirs(lowerer, a, "zap_os_makedirs", false),
        "rename" => call_void(lowerer, "zap_os_rename", a, true),
        "replace" => call_void(lowerer, "zap_os_replace", a, true),
        "renames" => call_void(lowerer, "zap_os_renames", a, true),
        "removedirs" => call_void(lowerer, "zap_os_removedirs", a, true),
        "stat" => super::fs::lower_stat(lowerer, a[0])?,
        "scandir" => lowerer.lower_fs_scandir(a[0]),
        "walk" => lowerer.lower_fs_walk("zap_os_walk", a),
        "remove" | "unlink" => call_void(lowerer, "zap_os_remove", a, true),
        "rmdir" => call_void(lowerer, "zap_os_rmdir", a, true),
        "listdir" => call_ret(lowerer, "zap_os_listdir", a, Ty::List(Elem::Ptr), true),
        "path_join" => call_ret(lowerer, "zap_os_path_join", a, Ty::Ptr, false),
        "path_exists" => call_bool(lowerer, "zap_os_path_exists", a),
        "path_basename" => call_ret(lowerer, "zap_os_path_basename", a, Ty::Ptr, false),
        "path_dirname" => call_ret(lowerer, "zap_os_path_dirname", a, Ty::Ptr, false),
        // Filesystem gaps (#968, D-0211). environ() builds a dict[str,str]
        // (key + value are plain str reference words -> Elem::Ptr).
        "environ" => call_ret(
            lowerer,
            "zap_os_environ",
            a,
            Ty::Dict(Elem::Ptr, Elem::Ptr),
            true,
        ),
        "sep" => call_ret(lowerer, "zap_os_sep", a, Ty::Ptr, false),
        "path_isabs" => call_bool(lowerer, "zap_os_path_isabs", a),
        "path_expanduser" => call_ret(lowerer, "zap_os_path_expanduser", a, Ty::Ptr, false),
        "path_normpath" => call_ret(lowerer, "zap_os_path_normpath", a, Ty::Ptr, false),
        "path_abspath" => call_ret(lowerer, "zap_os_path_abspath", a, Ty::Ptr, true),
        "path_realpath" => call_ret(lowerer, "zap_os_path_realpath", a, Ty::Ptr, true),
        "path_relpath" => call_ret(lowerer, "zap_os_path_relpath", a, Ty::Ptr, true),
        // Tuple-returning decomposition (#1030, D-0219).
        "path_split" => build_path_pair(
            lowerer,
            a[0],
            "zap_os_path_split_head",
            "zap_os_path_split_tail",
        ),
        "path_splitext" => build_path_pair(
            lowerer,
            a[0],
            "zap_os_path_splitext_root",
            "zap_os_path_splitext_ext",
        ),
        _ => return Ok(None),
    }))
}
