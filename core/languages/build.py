#!/usr/bin/env python3
"""Makes all.jsonl, the languages Visionaire knows: one line of JSON each.

    python3 languages/build.py [folder with CotEditor's *.cotsyntax]

What is written by hand is below. Word lists, file names, outlines and
completions of other languages come from CotEditor's syntax definitions
(Apache License 2.0, see NOTICE). Without that folder only the languages
below are made again and the rest is kept as it is.
"""
import json, sys
from pathlib import Path

HERE = Path(__file__).parent
OUT = HERE / "all.jsonl"
KINDS = {"keywords": "keyword", "commands": "function", "types": "type", "attributes": "attribute", "variables": "variable",
         "values": "value", "numbers": "number", "strings": "string", "characters": "string", "comments": "comment"}
C_STR = [{"b": '"', "e": '"', "esc": "\\"}, {"b": "'", "e": "'", "esc": "\\"}]
C = dict(line=["//"], block=[["/*", "*/"]], str=C_STR, open=["{", "[", "("], close=["}", "]", ")"])
HASH = dict(line=["#"], str=C_STR, open=["{", "[", "("], close=["}", "]", ")"])


def w(s): return s.split()


C_KEYS = "auto break case const continue default do else enum extern for goto if inline register restrict return sizeof static struct switch typedef union volatile while _Alignas _Alignof _Atomic _Generic _Noreturn _Static_assert _Thread_local alignas alignof constexpr static_assert thread_local typeof"
C_TYPES = "void char short int long float double signed unsigned bool _Bool _Complex size_t ssize_t ptrdiff_t intptr_t uintptr_t int8_t int16_t int32_t int64_t uint8_t uint16_t uint32_t uint64_t wchar_t char16_t char32_t FILE va_list"
CPP_KEYS = C_KEYS + " and and_eq asm bitand bitor catch class co_await co_return co_yield compl concept consteval constinit const_cast decltype delete dynamic_cast explicit export final friend import module mutable namespace new noexcept not not_eq operator or or_eq override private protected public reinterpret_cast requires static_cast template this throw try typeid typename using virtual xor xor_eq"
JS_KEYS = "async await break case catch class const continue debugger default delete do else export extends finally for from function get if import in instanceof let new of return set static super switch this throw try typeof var void while with yield"
JS_TYPES = "Array ArrayBuffer BigInt Boolean DataView Date Error Function Infinity Intl JSON Map Math Number Object Promise Proxy RangeError Reflect RegExp Set String Symbol TypeError WeakMap WeakSet"
TS_KEYS = JS_KEYS + " abstract accessor as asserts declare enum implements infer interface is keyof module namespace out override private protected public readonly satisfies type unique using"
SH_KEYS = "if then else elif fi case esac for select while until do done in function time coproc"
SH_CMDS = "alias bg bind break builtin caller cd command compgen complete continue declare dirs disown echo enable eval exec exit export false fc fg getopts hash help history jobs kill let local logout mapfile popd printf pushd pwd read readarray readonly return set shift shopt source suspend test times trap true type typeset ulimit umask unalias unset wait"
MULTI = [{"b": "`", "e": "`", "esc": "\\", "multi": True, "interp": ["${", "}"]}]
F, T, N, S = "function", "container", "", "separator"
JS_OUT = [[F, r"^([\t ]*)(?:export\s+)?(?:default\s+)?(?:async\s+)?function\s*\*?\s*(\w+)", "$1$2"], [T, r"^([\t ]*)(?:export\s+)?(?:default\s+)?(?:abstract\s+)?class\s+(\w+)", "$1$2"],
          [F, r"^([\t ]*)(?:export\s+)?(?:const|let|var)\s+(\w+)\s*(?::[^=]+)?=\s*(?:async\s*)?(?:\([^)]*\)|\w+)\s*(?::[^=]+)?=>", "$1$2"],
          [F, r"^([\t ]+)(?:(?:static|async|get|set|public|private|protected|readonly|override)\s+)*(?!(?:if|for|while|switch|catch|return|function)\b)(#?\w+)\s*(?:<[^>]*>)?\([^;]*\)\s*(?::[^{;]+)?\{\s*$", "$1$2"]]
C_OUT = [[F, r"^(?!\s*(?:return|else|if|for|while|switch|typedef)\b)[\w*&:<>,~\[\]\t ]*?\b([\w:~]+)[ \t]*\([^;]*(?:\)[^;]*)?$", "$1"], [T, r"^\s*(?:typedef\s+)?(?:struct|enum|union|class|namespace)\s+(\w+)[^;(]*$", "$1"],
         [S, r"^#pragma\s+mark\s+-?\s*(.*)$", "$1"]]
SWIFT_MOD = r"(?:(?:public|private|fileprivate|internal|open|package|static|class|final|override|mutating|nonmutating|nonisolated|indirect|lazy|weak|unowned|convenience|required|isolated|async|@\w+(?:\([^)]*\))?)\s+)*"

OWN = [
    dict(C, name="Rust", ext=["rs"], block=[["/*", "*/", True]], flags=["caps", "calls", "props", "macros", "lifetimes", "attrs"],
         str=[{"b": '"', "e": '"', "esc": "\\", "multi": True, "pre": ["b", "c"]}, {"b": "r#", "raw": True, "multi": True}, {"b": 'r"', "e": '"', "multi": True}, {"b": 'br"', "e": '"', "multi": True}, {"b": "'", "e": "'", "esc": "\\", "char": True}],
         words=dict(keyword=w("as async await break const continue crate dyn else enum extern fn for gen if impl in let loop macro match mod move mut pub ref return self Self static struct super trait type union unsafe use where while yield"),
                    type=w("bool char f16 f32 f64 f128 i8 i16 i32 i64 i128 isize str u8 u16 u32 u64 u128 usize"), value=w("true false")),
         outline=[[F, r"^([\t ]*)(?:pub(?:\([^)]*\))?\s+)?(?:default\s+)?(?:const\s+)?(?:async\s+)?(?:unsafe\s+)?(?:extern\s+\"[^\"]*\"\s+)?fn\s+(\w+)", "$1$2"], [T, r"^([\t ]*)(?:pub(?:\([^)]*\))?\s+)?(?:unsafe\s+)?(?:struct|enum|union|trait|mod|macro_rules!)\s+(\w+)", "$1$2"], [T, r"^([\t ]*)(?:unsafe\s+)?(impl\b[^{]*?)\s*(?:\{|where|$)", "$1$2"]]),
    dict(C, name="Swift", ext=["swift"], interp=["swift"], block=[["/*", "*/", True]], flags=["caps", "calls", "props", "attrs", "directives"],
         str=[{"b": '"""', "e": '"""', "esc": "\\", "multi": True}, {"b": '#"', "e": '"#', "multi": True}, {"b": '"', "e": '"', "esc": "\\"}],
         words=dict(keyword=w("actor any as associatedtype async await borrowing break case catch class consuming continue convenience copy default defer deinit didSet do dynamic each else enum extension fallthrough fileprivate final for func get guard if import in indirect infix init inout internal is isolated lazy let macro mutating nonisolated nonmutating open operator optional override package postfix precedencegroup prefix private protocol public repeat required rethrows return self Self sending set some static struct subscript super switch throw throws try typealias unowned unsafe var weak where while willSet"),
                    type=w("Any AnyObject Array Bool Character Dictionary Double Float Int Int8 Int16 Int32 Int64 Never Optional Result Set String UInt UInt8 UInt16 UInt32 UInt64 Void"), value=w("true false nil")),
         outline=[[F, r"^([\t ]*)" + SWIFT_MOD + r"(?:func\s+([^\s(<]+)|(init|deinit|subscript)\b)", "$1$2$3"], [T, r"^([\t ]*)" + SWIFT_MOD + r"(?:class|struct|enum|protocol|extension|actor)\s+(?!func|var|let)([\w.]+)", "$1$2"], [S, r"^\s*//\s*MARK:\s*-?\s*(.*)$", "$1"]]),
    dict(C, name="C", ext=["c", "h"], flags=["calls", "props", "directives"], words=dict(keyword=w(C_KEYS), type=w(C_TYPES), value=w("true false NULL nullptr")), outline=C_OUT),
    dict(C, name="C++", ext=w("cpp cc cxx c++ hpp hh hxx h++ ipp inl"), flags=["caps", "calls", "props", "directives"], words=dict(keyword=w(CPP_KEYS), type=w(C_TYPES + " string vector map set unordered_map unique_ptr shared_ptr optional variant string_view"), value=w("true false NULL nullptr")),
         str=[{"b": 'R"(', "e": ')"', "multi": True}] + C_STR, outline=C_OUT),
    dict(C, name="Objective-C", ext=["m", "mm"], flags=["caps", "calls", "props", "directives", "attrs"], words=dict(keyword=w(C_KEYS + " in out inout bycopy byref oneway self super nonatomic strong weak copy assign retain readonly readwrite atomic nullable nonnull"), type=w(C_TYPES + " id instancetype BOOL Class SEL IMP NSInteger NSUInteger CGFloat"), value=w("YES NO nil Nil NULL true false")),
         outline=[[F, r"^([-+]\s*\([^)]*\)\s*[^{;]+)", "$1"], [T, r"^@(?:interface|implementation|protocol)\s+(\w+)", "$1"], [S, r"^#pragma\s+mark\s+-?\s*(.*)$", "$1"]]),
    dict(C, name="C#", ext=["cs", "csx"], flags=["caps", "calls", "props", "directives"], str=[{"b": '"""', "e": '"""', "multi": True}, {"b": '@"', "e": '"', "multi": True}, {"b": '"', "e": '"', "esc": "\\", "pre": ["$", "$@", "@$"]}, C_STR[1]],
         words=dict(keyword=w("abstract add alias and as ascending async await base break by case catch checked class const continue default delegate descending do dynamic else enum equals event explicit extern file finally fixed for foreach from get global goto group if implicit in init interface internal into is join let lock managed nameof namespace new not notnull on operator or orderby out override params partial private protected public readonly record ref remove required return scoped sealed select set sizeof stackalloc static struct switch this throw try typeof unchecked unmanaged unsafe using value var virtual volatile when where while with yield"),
                    type=w("bool byte char decimal double float int long nint nuint object sbyte short string uint ulong ushort void"), value=w("true false null")),
         outline=[[T, r"^([\t ]*)(?:\w+\s+)*(?:class|struct|interface|enum|record|namespace)\s+([\w.]+)", "$1$2"], [F, r"^([\t ]*)(?:(?:public|private|protected|internal|static|virtual|override|abstract|async|sealed|partial|extern|unsafe|new)\s+)+[\w<>\[\],.? ]*?\b(\w+)\s*(?:<[^>]*>)?\([^;]*$", "$1$2"]]),
    dict(C, name="Go", ext=["go"], files=["go.mod", "go.sum", "go.work"], flags=["calls", "props"], str=C_STR + [{"b": "`", "e": "`", "multi": True}],
         words=dict(keyword=w("break case chan const continue default defer else fallthrough for func go goto if import interface map package range return select struct switch type var"),
                    type=w("any bool byte comparable complex64 complex128 error float32 float64 int int8 int16 int32 int64 rune string uint uint8 uint16 uint32 uint64 uintptr"), value=w("true false nil iota"),
                    function=w("append cap clear close complex copy delete imag len make max min new panic print println real recover")),
         outline=[[F, r"^func\s+(?:\([^)]*\)\s*)?(\w+)", "$1"], [T, r"^type\s+(\w+)", "$1"]]),
    dict(C, name="Java", ext=["java", "jav"], flags=["caps", "calls", "props", "attrs"], str=[{"b": '"""', "e": '"""', "esc": "\\", "multi": True}] + C_STR,
         words=dict(keyword=w("abstract assert break case catch class const continue default do else enum exports extends final finally for goto if implements import instanceof interface module native new non-sealed open opens package permits private protected provides public record requires return sealed static strictfp super switch synchronized this throw throws to transient transitive try uses var volatile when while with yield"),
                    type=w("boolean byte char double float int long short void"), value=w("true false null")),
         outline=[[T, r"^([\t ]*)(?:(?:public|private|protected|static|final|abstract|sealed|non-sealed)\s+)*(?:class|interface|enum|record|@interface)\s+(\w+)", "$1$2"], [F, r"^([\t ]*)(?:(?:public|private|protected|static|final|abstract|synchronized|native|default)\s+)+(?:<[^>]*>\s*)?(?:[\w<>\[\],.?]+\s+)*(\w+)\s*\([^;]*$", "$1$2"]]),
    dict(C, name="Kotlin", ext=["kt", "kts"], block=[["/*", "*/", True]], flags=["caps", "calls", "props", "attrs"], str=[{"b": '"""', "e": '"""', "multi": True}] + C_STR,
         words=dict(keyword=w("abstract actual annotation as break by catch class companion const constructor continue crossinline data delegate do dynamic else enum expect external field file final finally for fun get if import in infix init inline inner interface internal is it lateinit noinline object open operator out override package param private property protected public receiver reified return sealed set setparam super suspend tailrec this throw try typealias typeof val value var vararg when where while"),
                    type=w("Any Array Boolean Byte Char Double Float Int List Long Map Nothing Set Short String Unit"), value=w("true false null")),
         outline=[[F, r"^([\t ]*)(?:\w+\s+)*fun\s+(?:<[^>]*>\s*)?([\w.]+)", "$1$2"], [T, r"^([\t ]*)(?:\w+\s+)*(?:class|interface|object)\s+(\w+)", "$1$2"]]),
    dict(C, name="Scala", ext=["scala", "sc", "sbt"], block=[["/*", "*/", True]], flags=["caps", "calls", "props", "attrs"], str=[{"b": '"""', "e": '"""', "multi": True, "pre": ["s", "f", "raw"]}, {"b": '"', "e": '"', "esc": "\\", "pre": ["s", "f", "raw"]}, dict(C_STR[1], char=True)],
         words=dict(keyword=w("abstract case catch class def derives do else end enum export extends extension final finally for forSome given if implicit import infix inline lazy match new object opaque open override package private protected return sealed super then this throw trait transparent try type using val var while with yield"),
                    type=w("Any AnyRef AnyVal Array Boolean Byte Char Double Float Int List Long Map Nothing Option Seq Set Short String Unit"), value=w("true false null None Nil")),
         outline=[[F, r"^([\t ]*)(?:\w+\s+)*def\s+(\S+?)[\s(\[:=]", "$1$2"], [T, r"^([\t ]*)(?:\w+\s+)*(?:class|object|trait|enum|given)\s+(\w+)", "$1$2"]]),
    dict(C, name="JavaScript", ext=w("js mjs cjs jsx"), files=["Jakefile"], interp=["node", "deno", "bun"], flags=["caps", "calls", "props", "regex", "jsx"], str=C_STR + MULTI,
         words=dict(keyword=w(JS_KEYS), type=w(JS_TYPES), value=w("true false null undefined NaN Infinity")), outline=JS_OUT),
    dict(C, name="TypeScript", ext=w("ts tsx mts cts"), interp=["ts-node", "tsx"], flags=["caps", "calls", "props", "regex", "attrs", "jsx"], str=C_STR + MULTI,
         words=dict(keyword=w(TS_KEYS), type=w(JS_TYPES + " any bigint boolean never number object string symbol unknown void Partial Pick Omit Record Readonly Required ReturnType"), value=w("true false null undefined NaN Infinity")),
         outline=JS_OUT[:2] + [[T, r"^([\t ]*)(?:export\s+)?(?:declare\s+)?(?:const\s+)?(?:interface|type|enum|namespace)\s+(\w+)", "$1$2"]] + JS_OUT[2:]),
    dict(HASH, name="Python", ext=w("py pyi pyw pyx"), files=["SConstruct", "SConscript", "wscript"], interp=["python", "python3", "python2"], flags=["caps", "calls", "props", "attrs"], fold="indent", open=[":", "{", "[", "("],
         str=[{"b": q * 3, "e": q * 3, "esc": "\\", "multi": True, "pre": P} for P in [w("r b f u t rb br fr rf R B F")] for q in "\"'"] + [{"b": q, "e": q, "esc": "\\", "pre": w("r b f u t rb br fr rf R B F")} for q in "\"'"],
         words=dict(keyword=w("and as assert async await break case class continue def del elif else except finally for from global if import in is lambda match nonlocal not or pass raise return try type while with yield"),
                    type=w("bool bytearray bytes complex dict float frozenset int list object set str tuple type"), value=w("True False None NotImplemented Ellipsis"), variable=w("self cls __name__ __file__ __doc__"),
                    function=w("abs all any ascii bin breakpoint callable chr classmethod compile delattr dir divmod enumerate eval exec filter format getattr globals hasattr hash help hex id input isinstance issubclass iter len locals map max memoryview min next oct open ord pow print property range repr reversed round setattr slice sorted staticmethod sum super vars zip")),
         outline=[[F, r"^([\t ]*)(?:async\s+)?def\s+(\w+)", "$1$2"], [T, r"^([\t ]*)class\s+(\w+)", "$1$2"]]),
    dict(HASH, name="Ruby", ext=w("rb rake gemspec ru podspec"), files=w("Rakefile Gemfile Podfile Fastfile Vagrantfile Brewfile Guardfile Capfile config.ru"), interp=["ruby", "irb"], flags=["caps", "calls", "props", "symbols", "heredoc", "sigils"], block=[["=begin", "=end"]], fold="indent",
         open=w("do def class module if unless while until case begin else elsif when rescue ensure { [ ("), str=[dict(s, multi=False) for s in C_STR] + [{"b": "`", "e": "`", "esc": "\\"}],
         words=dict(keyword=w("BEGIN END alias and begin break case class def defined? do else elsif end ensure extend for if in include module next not or prepend private protected public raise redo require require_relative rescue retry return self super then undef unless until when while yield attr_accessor attr_reader attr_writer"), value=w("true false nil __FILE__ __LINE__"), function=w("p print puts loop lambda proc format gets")),
         outline=[[F, r"^([\t ]*)def\s+([\w.?!=]+)", "$1$2"], [T, r"^([\t ]*)(?:class|module)\s+([\w:]+)", "$1$2"]]),
    dict(C, name="PHP", ext=w("php phtml php3 php4 php5 phps"), interp=["php"], engine="php", line=["//", "#"], flags=["caps", "calls", "props", "sigils", "heredoc"], ci=True, str=[dict(s, multi=True) for s in C_STR],
         words=dict(keyword=w("abstract and array as break callable case catch class clone const continue declare default do echo else elseif empty enddeclare endfor endforeach endif endswitch endwhile enum exit extends final finally fn for foreach from function global goto if implements include include_once instanceof insteadof interface isset list match namespace new or print private protected public readonly require require_once return static switch throw trait try unset use var while xor yield"),
                    type=w("bool float int iterable mixed never object string void self parent"), value=w("true false null __CLASS__ __DIR__ __FILE__ __FUNCTION__ __LINE__ __METHOD__ __NAMESPACE__")),
         outline=[[F, r"^([\t ]*)(?:\w+\s+)*function\s+&?(\w+)", "$1$2"], [T, r"^([\t ]*)(?:\w+\s+)*(?:class|interface|trait|enum)\s+(\w+)", "$1$2"]]),
    dict(HASH, name="Shell Script", ext=w("sh bash zsh ksh command csh tcsh dash"), files=w(".bashrc .bash_profile .bash_aliases .bash_logout .zshrc .zshenv .zprofile .zlogin .zlogout .profile .envrc PKGBUILD"), interp=w("sh bash zsh ksh csh tcsh dash"), flags=["shell", "sigils", "heredoc", "hashspace"], open=w("then do else { ( in"), close=w("fi done esac } )"),
         str=[{"b": '"', "e": '"', "esc": "\\", "multi": True}, {"b": "'", "e": "'", "multi": True}, {"b": "`", "e": "`", "esc": "\\"}], words=dict(keyword=w(SH_KEYS), function=w(SH_CMDS)),
         outline=[[F, r"^\s*(?:function\s+)?([\w:.-]+)\s*\(\)", "$1"], [F, r"^\s*function\s+([\w:.-]+)", "$1"]]),
    dict(HASH, name="Fish", ext=["fish"], interp=["fish"], flags=["shell", "sigils", "hashspace"], fold="indent", open=w("begin function if else while for switch case"), words=dict(keyword=w("and begin break case continue else end for function if in not or return switch while"), function=w(SH_CMDS + " set_color string math status")), outline=[[F, r"^\s*function\s+(\S+)", "$1"]]),
    dict(name="SQL", ext=w("sql ddl dml pgsql psql"), line=["--"], block=[["/*", "*/"]], ci=True, flags=["calls"], str=[{"b": "'", "e": "'", "multi": True}, {"b": '"', "e": '"'}, {"b": "`", "e": "`"}], open=["("], close=[")"],
         words=dict(keyword=w("add all alter analyze and any as asc begin between by cascade case check collate column commit conflict constraint create cross cube current database default deferrable delete desc distinct do drop each else elseif end escape except exec execute exists explain fetch filter first for foreign from full function grant group grouping having if ignore ilike in index inner insert instead intersect into is isnull join key last lateral left like limit loop materialized merge natural next not nothing notnull nulls of offset on only or order outer over partition plan pragma prepare primary procedure recursive references reindex release rename replace restrict return returning returns revoke right rollback rollup row rows savepoint schema select sequence set table temp temporary then to transaction trigger truncate union unique unlogged update using vacuum values view virtual when where window with without"),
                    type=w("array bigint bigserial binary bit blob bool boolean bytea char character date datetime decimal double enum float inet int int2 int4 int8 integer interval json jsonb money nchar numeric nvarchar precision real serial smallint text time timestamp timestamptz tinyint uuid varbinary varchar xml"), value=w("true false null current_date current_time current_timestamp"),
                    function=w("abs avg cast ceil coalesce concat count date_trunc dense_rank extract first_value floor greatest lag last_value lead least length lower max min now nullif rank round row_number substr substring sum trim upper")),
         outline=[[F, r"(?i)^\s*create\s+(?:or\s+replace\s+)?(?:temp(?:orary)?\s+|unique\s+|materialized\s+)*(table|view|index|function|procedure|trigger|type|schema)\s+(?:if\s+not\s+exists\s+)?([\w.\"`]+)", "$1 $2"]]),
    dict(name="HTML", ext=w("html htm xhtml shtml"), engine="markup", block=[["<!--", "-->"]], kind="markup", fold="indent", flags=["html"], outline=[[T, r"(?i)<(h[1-6])[^>]*>(.*?)(?:</|$)", "$1 $2"], [T, r"(?i)<(title)>(.*?)</title>", "$2"]]),
    dict(name="Vue", ext=["vue", "svelte", "astro"], engine="markup", block=[["<!--", "-->"]], kind="markup", fold="indent", flags=["html"], outline=[[T, r"^<(template|script|style)", "$1"]]),
    dict(name="XML", ext=w("xml xsl xslt xsd rss atom plist storyboard xib entitlements xliff kml gpx rdf wsdl csproj props targets resx dae musicxml sdef"), engine="markup", kind="markup", block=[["<!--", "-->"]], fold="indent"),
    dict(name="SVG", ext=["svg"], engine="markup", kind="markup", block=[["<!--", "-->"]], fold="indent", outline=[[T, r"<(\w+)[^>]*\bid=\"([^\"]+)\"", "$1 #$2"]]),
    dict(name="CSS", ext=["css"], engine="css", block=[["/*", "*/"]], str=C_STR, open=["{"], close=["}"], outline=[[T, r"^([\t ]*)([^\s@/*{}][^{}]*?)\s*\{", "$1$2"], [T, r"^([\t ]*)(@(?:media|supports|keyframes|layer|container|font-face)[^{]*?)\s*\{", "$1$2"]]),
    dict(name="SCSS", ext=["scss", "sass", "less", "pcss"], engine="css", line=["//"], block=[["/*", "*/"]], str=C_STR, open=["{"], close=["}"], outline=[[T, r"^([\t ]*)([^\s/*{}][^{};]*?)\s*\{", "$1$2"]]),
    dict(name="JSON", ext=w("json jsonc json5 geojson webmanifest har ipynb jsonl ndjson topojson cottheme"), files=w(".babelrc .eslintrc .prettierrc .swcrc composer.lock Package.resolved .swift-format"), engine="json", kind="data", line=["//"], block=[["/*", "*/"]], str=C_STR[:1], open=["{", "["], close=["}", "]"]),
    dict(name="YAML", ext=w("yaml yml cff"), files=w(".clang-format .clang-tidy .clangd CITATION.cff"), engine="yaml", kind="data", line=["#"], fold="indent", open=[":", "{", "["], close=["}", "]"], outline=[[N, r"^([\w\"'./-]+)\s*:", "$1"], [N, r"^( {1,4})([\w\"'./-]+)\s*:", "$1$2"]]),
    dict(name="TOML", ext=["toml"], files=w("Cargo.lock Pipfile poetry.lock uv.lock"), engine="ini", kind="data", line=["#"], str=[{"b": '"""', "e": '"""', "esc": "\\", "multi": True}, {"b": "'''", "e": "'''", "multi": True}] + C_STR[:1] + [{"b": "'", "e": "'"}], fold="sections", outline=[[T, r"^\s*\[+([^\]]+)\]+", "$1"]]),
    dict(name="INI", ext=w("ini cfg conf desktop service inf reg editorconfig url"), files=w(".editorconfig .npmrc .hgrc .pylintrc setup.cfg"), engine="ini", kind="data", line=["#", ";"], str=C_STR[:1], fold="sections", outline=[[T, r"^\s*\[([^\]]+)\]", "$1"]]),
    dict(name="Properties", ext=["properties", "env"], files=w(".env .env.local .env.example"), engine="ini", kind="data", line=["#", "!"], str=C_STR),
    dict(name="Markdown", ext=w("md markdown mdown mkd mdwn mdx rmd qmd mkdn"), engine="markdown", kind="markup", block=[["<!--", "-->"]], fold="headings", outline=[[T, r"^(#{1,6})\s+(.+?)\s*#*$", "$1 $2"]]),
    dict(name="LaTeX", ext=w("tex ltx sty cls dtx ins"), engine="tex", kind="markup", line=["%"], block=[["\\begin{comment}", "\\end{comment}"]], fold="indent", open=["{", "["], close=["}", "]"], outline=[[T, r"^\s*\\(part|chapter|(?:sub)*section|(?:sub)?paragraph)\*?(?:\[[^\]]*\])?\{([^}]*)", "$2"], [N, r"^\s*\\begin\{(figure|table|equation|algorithm)\*?\}", "$1"]]),
    dict(name="Diff", ext=["diff", "patch"], engine="diff", kind="markup", fold="sections", outline=[[T, r"^(?:diff --git a/|\+\+\+ (?:b/)?)(\S+)", "$1"], [N, r"^@@ (.*)$", "$1"]]),
    dict(HASH, name="Makefile", ext=["mk", "mak", "make"], files=w("Makefile makefile GNUmakefile Makefile.am Makefile.in"), engine="make", tabs=True, fold="indent", flags=["sigils"], words=dict(keyword=w("define else endef endif export ifdef ifeq ifndef ifneq include override private undefine unexport vpath"), function=w("abspath addprefix addsuffix basename call dir error eval filter filter-out findstring firstword flavor foreach if info join lastword notdir origin patsubst realpath shell sort strip subst suffix value warning wildcard word wordlist words")),
         outline=[[F, r"^([\w./%$(){}-]+(?:\s+[\w./%$(){}-]+)*)\s*::?(?!=)", "$1"]]),
    dict(HASH, name="Dockerfile", ext=["dockerfile"], files=w("Dockerfile Containerfile"), ci=True, flags=["sigils", "hashspace"], words=dict(keyword=w("add arg as cmd copy entrypoint env expose from healthcheck label maintainer onbuild run shell stopsignal user volume workdir")), outline=[[T, r"(?i)^FROM\s+(.+)$", "$1"]]),
    dict(HASH, name="Git Ignore", ext=["gitignore"], files=w(".gitignore .dockerignore .npmignore .prettierignore .eslintignore .gitattributes .ignore CODEOWNERS"), str=[], kind="data"),
    dict(name="Lua", ext=["lua", "luau", "rockspec"], interp=["lua", "luajit"], line=["--"], block=[["--[[", "]]"], ["--[=[", "]=]"]], str=C_STR + [{"b": "[[", "e": "]]", "multi": True}], flags=["calls", "props"], fold="indent", open=w("then do else repeat function { ("), close=w("end until } )"),
         words=dict(keyword=w("and break do else elseif end for function goto if in local not or repeat return then until while"), value=w("true false nil _G _VERSION"), variable=["self"], function=w("assert collectgarbage dofile error getmetatable ipairs load loadfile next pairs pcall print rawequal rawget rawlen rawset require select setmetatable tonumber tostring type xpcall")),
         outline=[[F, r"^([\t ]*)(?:local\s+)?function\s+([\w.:]+)", "$1$2"], [F, r"^([\t ]*)(?:local\s+)?([\w.]+)\s*=\s*function", "$1$2"]]),
    dict(C, name="Zig", ext=["zig", "zon"], block=[], flags=["caps", "calls", "props", "attrs"], words=dict(keyword=w("addrspace align allowzero and anyframe anytype asm async await break callconv catch comptime const continue defer else enum errdefer error export extern fn for if inline linksection noalias noinline nosuspend opaque or orelse packed pub resume return struct suspend switch test threadlocal try union unreachable usingnamespace var volatile while"), type=w("anyerror anyopaque bool c_int comptime_float comptime_int f16 f32 f64 i8 i16 i32 i64 i128 isize noreturn type u1 u8 u16 u32 u64 u128 usize void"), value=w("true false null undefined")), outline=[[F, r"^([\t ]*)(?:pub\s+)?(?:export\s+|inline\s+)?fn\s+(\w+)", "$1$2"], [T, r"^([\t ]*)(?:pub\s+)?const\s+(\w+)\s*=\s*(?:packed\s+|extern\s+)?(?:struct|enum|union)", "$1$2"]]),
    dict(HASH, name="Elixir", ext=["ex", "exs"], files=["mix.lock"], interp=["elixir"], flags=["caps", "calls", "props", "symbols", "attrs"], fold="indent", open=w("do else -> { [ ("), str=[{"b": '"""', "e": '"""', "esc": "\\", "multi": True}] + C_STR, words=dict(keyword=w("after alias and case catch cond def defdelegate defexception defguard defimpl defmacro defmodule defp defprotocol defstruct do else end fn for if import in not or quote raise receive require rescue super throw try unless unquote use when with"), value=w("true false nil")), outline=[[F, r"^([\t ]*)(?:def|defp|defmacro)\s+(\w+[?!]?)", "$1$2"], [T, r"^([\t ]*)(?:defmodule|defprotocol|defimpl)\s+([\w.]+)", "$1$2"]]),
    dict(HASH, name="Nix", ext=["nix"], block=[["/*", "*/"]], str=[{"b": "''", "e": "''", "multi": True}, {"b": '"', "e": '"', "esc": "\\", "multi": True}], flags=["props"], words=dict(keyword=w("assert else if in inherit let or rec then with"), value=w("true false null"), function=w("import builtins map toString fetchurl throw abort derivation"))),
    dict(HASH, name="Terraform", ext=["tf", "tfvars", "hcl", "nomad"], line=["#", "//"], block=[["/*", "*/"]], flags=["calls", "props"], str=C_STR[:1], words=dict(keyword=w("check data dynamic for for_each if import in locals module moved output provider removed resource terraform variable"), type=w("any bool list map number object set string tuple"), value=w("true false null")), outline=[[T, r"^(\w+)((?:\s+\"[^\"]+\")*)\s*\{", "$1$2"]]),
    dict(HASH, name="GraphQL", ext=["graphql", "gql"], str=[{"b": '"""', "e": '"""', "multi": True}] + C_STR[:1], flags=["caps", "attrs", "sigils"], words=dict(keyword=w("directive enum extend fragment implements input interface mutation on query repeatable scalar schema subscription type union"), value=w("true false null")), outline=[[T, r"^(?:extend\s+)?(?:type|input|enum|interface|union|scalar|fragment|query|mutation|subscription)\s+(\w+)", "$1"]]),
    dict(HASH, name="CMake", ext=["cmake"], files=["CMakeLists.txt"], ci=True, block=[["#[[", "]]"]], str=C_STR[:1], flags=["calls", "sigils"], fold="indent", words=dict(keyword=w("else elseif endforeach endfunction endif endmacro endwhile foreach function if macro return while and or not strequal version_greater"), value=w("on off true false public private interface")), outline=[[F, r"(?i)^\s*(?:function|macro)\s*\(\s*(\w+)", "$1"]]),
    dict(HASH, name="Nginx", ext=["nginx", "nginxconf"], files=["nginx.conf"], flags=["sigils"], words=dict(keyword=w("events geo http if include limit_except location map return rewrite server set stream types upstream listen server_name root index proxy_pass try_files add_header error_page"), value=w("on off")), outline=[[T, r"^([\t ]*)((?:server|location|upstream|http|events|map)\b[^{]*?)\s*\{", "$1$2"]]),
    dict(C, name="GLSL", ext=w("glsl vert frag geom comp tesc tese hlsl wgsl fx"), flags=["calls", "props", "directives"], words=dict(keyword=w("attribute break buffer case centroid const continue default discard do else flat for fn highp if in inout invariant layout let lowp mediump out precision return shared smooth struct switch uniform var varying while"), type=w("bool float half int uint double void vec2 vec3 vec4 ivec2 ivec3 ivec4 mat2 mat3 mat4 float2 float3 float4 float4x4 sampler2D samplerCube texture2D f32 i32 u32"), value=w("true false"))),
    dict(C, name="Solidity", ext=["sol"], flags=["caps", "calls", "props"], words=dict(keyword=w("abstract anonymous as assembly break calldata case catch constant constructor continue contract delete do else emit enum error event external fallback final for function if immutable import indexed interface internal is let library mapping memory modifier new override payable pragma private public pure receive return returns revert storage struct super switch this throw try type unchecked using view virtual while"), type=w("address bool bytes bytes32 int int256 string uint uint8 uint256"), value=w("true false wei gwei ether")), outline=[[F, r"^([\t ]*)(?:function|modifier|event)\s+(\w+)", "$1$2"], [T, r"^\s*(?:abstract\s+)?(?:contract|interface|library|struct)\s+(\w+)", "$1"]]),
    dict(C, name="Groovy", ext=["groovy", "gradle", "gvy"], files=["Jenkinsfile"], flags=["caps", "calls", "props", "attrs"], str=[{"b": '"""', "e": '"""', "esc": "\\", "multi": True}, {"b": "'''", "e": "'''", "esc": "\\", "multi": True}] + C_STR, words=dict(keyword=w("abstract as assert break case catch class const continue def default do else enum extends final finally for goto if implements import in instanceof interface new package private protected public return static super switch this throw throws trait try var while"), type=w("boolean byte char double float int long short void String"), value=w("true false null"))),
    dict(name="OCaml", ext=["ml", "mli", "fs", "fsx", "fsi"], block=[["(*", "*)", True]], line=["//"], str=[{"b": '"""', "e": '"""', "multi": True}] + C_STR[:1], flags=["caps", "props"], fold="indent", open=w("= -> then else do begin struct ( [ {"), close=w("end ) ] }"), words=dict(keyword=w("and as assert begin class constraint do done downto else end exception external for fun function functor if in include inherit initializer lazy let match member method module mutable namespace new nonrec object of open or override private rec sig struct then to try type use val virtual when while with yield"), type=w("array bool bytes char exn float format int list option ref string unit"), value=w("true false None Some")), outline=[[F, r"^([\t ]*)let\s+(?:rec\s+|inline\s+)?(\w+)", "$1$2"], [T, r"^([\t ]*)(?:module|type)\s+(?:rec\s+)?(\w+)", "$1$2"]]),
    dict(name="Clojure", ext=w("clj cljs cljc edn"), line=[";"], str=C_STR[:1], extra="-?!*+<>=/&%", flags=["symbols"], fold="brackets", open=["(", "[", "{"], close=[")", "]", "}"], words=dict(keyword=w("case catch cond cond-> def defmacro defmethod defmulti defn defn- defonce defprotocol defrecord deftype do doseq dotimes finally fn for if if-let if-not import let letfn loop new ns quote recur reify require throw try use var when when-let when-not while"), value=w("true false nil"), function=w("apply assoc concat conj cons contains? count dissoc empty? filter first get into keys last map merge not nth partial println range reduce remove rest second select-keys seq some sort str swap! reset! update vals vec")), outline=[[F, r"^\s*\((?:defn-?|def|defmacro|defmulti|defmethod|defonce|defprotocol|defrecord)\s+(\S+)", "$1"]]),
    dict(name="Batch", ext=["bat", "cmd"], line=["::", "rem ", "REM "], ci=True, str=C_STR[:1] and [{"b": '"', "e": '"'}], open=["("], close=[")"], words=dict(keyword=w("call do else enabledelayedexpansion endlocal errorlevel exist exit for goto if in not setlocal shift"), function=w("cd cls copy del dir echo md mkdir move pause popd pushd rd ren rmdir set start timeout type xcopy")), outline=[[F, r"^:(\w+)", "$1"]]),
    dict(name="reStructuredText", ext=["rst", "rest"], kind="markup", engine="code", fold="indent", lead=[".. "], open=["::"], str=[],
         rules=[["string", r"``.+?``"], ["keyword", r"(?<!\w)\*\*[^*]+\*\*(?!\w)"], ["type", r"(?<![\w*])\*[^*\s][^*]*\*(?!\w)"], ["function", r":[\w:-]+:(?=`)"], ["link", r"`[^`]+`_{0,2}"], ["heading", r"^([-=`:.'\"~^_*+#])\1{2,}$"], ["attribute", r"^\s*:[\w -]+:(?=\s|$)"], ["value", r"^\s*(?:[-*+]|\d+\.|#\.)(?=\s)"]],
         outline=[[T, r"^(\S.*)\n([-=`:.'\"~^_*+#])\2{2,}$", "$1"]]),
    dict(name="Log", ext=["log"], kind="data", rules=[["number", r"\b\d{4}-\d\d-\d\d[T ]\d\d:\d\d(?::\d\d(?:[.,]\d+)?)?(?:Z|[+-]\d\d:?\d\d)?"], ["invalid", r"\b(?:ERROR|FATAL|CRITICAL|SEVERE|Error|error)\b"], ["value", r"\b(?:WARN|WARNING|Warning|warning)\b"], ["keyword", r"\b(?:INFO|NOTICE|DEBUG|TRACE)\b"], ["string", r"\"[^\"]*\""]]),
    dict(name="CSV", ext=["csv", "tsv", "psv"], engine="csv", kind="data"),
    dict(name="Plain Text", ext=["txt", "text"], kind="text", engine="none"),
]
# What the lexer of CotEditor's word lists can't know by itself.
MORE = {
    "Haskell": dict(flags=["caps"], fold="indent"), "Dart": dict(flags=["caps", "calls", "props", "attrs"]), "D": dict(flags=["caps", "calls", "props", "attrs"]),
    "Julia": dict(flags=["caps", "calls", "props", "attrs"], fold="indent"), "R": dict(flags=["calls"]), "Perl": dict(flags=["calls", "sigils", "heredoc"]),
    "PowerShell": dict(flags=["sigils", "props"]), "Metal": dict(flags=["calls", "props", "directives"]), "Protocol Buffers": dict(flags=["caps"]),
    "CoffeeScript": dict(flags=["caps", "calls", "props", "attrs"], fold="indent"), "Mojo": dict(flags=["caps", "calls", "props", "attrs"], fold="indent"), "Erlang": dict(flags=["calls"]),
    "AWK": dict(flags=["calls", "sigils"]), "Tcl": dict(flags=["sigils"]), "MATLAB": dict(flags=["calls"], fold="indent"), "Pascal": dict(fold="indent"), "Verilog": dict(fold="indent"),
    "VHDL": dict(fold="indent"), "Fortran": dict(fold="indent"), "Ada": dict(fold="indent", flags=["attrs"]), "AppleScript": dict(fold="indent"), "Git Config": dict(engine="ini", fold="sections"),
}
SKIP = {"Rich Text Format"}


def ours(p):
    """A pattern for ICU as one for the engine here."""
    return p.replace("(?<=</?)", "(?<=<|</)").replace("\\R", "(?:\\r\\n?|\\n)").replace("\\T", "")


def cot(folder):
    """One of CotEditor's syntaxes as one of ours."""
    def load(p): return json.loads((folder / p).read_text()) if (folder / p).exists() else None
    info, edit = load("Info.json") or {}, load("Edit.json") or {}
    high, outline, done = load("Regex/Highlights.json") or {}, load("Regex/Outlines.json") or [], load("Completion.json") or []
    fm, com = info.get("fileMap", {}), edit.get("comment", {})
    d = dict(name=folder.stem, kind=info.get("kind", "code"), ext=fm.get("extensions", []), files=fm.get("filenames", []), interp=fm.get("interpreters", []))
    d["line"] = [c["begin"] for c in com.get("inlines", []) if not c.get("leadingOnly")]
    d["lead"] = [c["begin"] for c in com.get("inlines", []) if c.get("leadingOnly")]
    d["block"] = [[c["begin"], c["end"]] + ([True] if c.get("isNestable") else []) for c in com.get("blocks", [])]
    strs = []
    for s in edit.get("stringDelimiters", []) + edit.get("characterDelimiters", []):
        one = {"b": s["begin"], "e": s["end"]}
        if s.get("escapeCharacter"): one["esc"] = s["escapeCharacter"]
        if s.get("isMultiline"): one["multi"] = True
        if s.get("prefixes"): one["pre"] = s["prefixes"]
        # A slash is a division more often than a regular expression.
        if one["b"] != "/" and one not in strs: strs.append(one)
    d["str"] = sorted(strs, key=lambda s: -len(s["b"]))
    pairs = [(b["begin"], b.get("end", "")) for b in edit.get("indentation", {}).get("blockDelimiters", [])]
    d["open"], d["close"] = [b for b, _ in pairs], [e for _, e in pairs if e]
    words, rules, plain, low = {}, [], 0, 0
    for key, items in high.items():
        kind = KINDS[key]
        for i in items:
            begin, end = i["begin"], i.get("end")
            if i.get("regularExpression"):
                # Patterns are looked for in one line at a time.
                if "\\R" in begin or "\\n" in begin: continue
                if end: begin = f"(?:{begin}).*?(?:{end})"
                begin = ours(begin)
                if kind != "number" or folder.stem in ("Assembly", "Diff"): rules.append([kind, begin] + ([True] if i.get("ignoreCase") else []))
            elif end: rules.append([kind, "".join("\\" + c if not c.isalnum() else c for c in begin) + ".*?" + "".join("\\" + c if not c.isalnum() else c for c in end)])
            else:
                words.setdefault(kind, []).append(begin)
                plain += 1
                low += bool(i.get("ignoreCase"))
    d["words"], d["rules"], d["ci"] = words, rules, low * 2 > plain
    odd = {c for ws in words.values() for x in ws for c in x if not (c.isalnum() or c in "_ ")}
    d["extra"] = "".join(sorted(c for c in odd if c in "-?!*+<>=/&%.$@#:\\"))
    d["outline"] = [[{"container": T, "function": F, "separator": S}.get(o.get("kind"), N), ours(o["pattern"]), o.get("template") or "$0"] + ([True] if o.get("ignoreCase") else []) for o in outline if o.get("pattern")]
    d["complete"] = [c["text"] for c in done]
    return d


def main():
    done = {d["name"]: d for d in map(json.loads, OUT.read_text().splitlines())} if OUT.exists() else {}
    if len(sys.argv) > 1:
        done = {}
        for folder in sorted(Path(sys.argv[1]).glob("*.cotsyntax")):
            if folder.stem not in SKIP: done[folder.stem] = cot(folder)
    for name, more in MORE.items():
        if name in done: done[name] = {**done[name], **more}
    for own in OWN:
        old = done.get(own["name"], {})
        done[own["name"]] = {**{k: old[k] for k in ("complete",) if old.get(k)}, **own}
    lines = [json.dumps({k: v for k, v in d.items() if v}, ensure_ascii=False, separators=(",", ":")) for _, d in sorted(done.items(), key=lambda i: i[0].lower())]
    OUT.write_text("\n".join(lines) + "\n")
    print(len(lines), "languages,", OUT.stat().st_size // 1024, "KB")


main()
