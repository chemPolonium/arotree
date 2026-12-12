# arotree

一个模仿 [otree](https://github.com/fioncat/otree) 的终端树形查看器，专门针对 **AUTOSAR ARXML** 做了增强。

它可以递归加载一个目录下的所有 `.arxml` 文件，建立全局 AUTOSAR 路径索引，并解析跨文件引用、`BASE` 相对引用和损坏引用。除了通用的 XML 树，还提供更适合阅读 ARXML 的“逻辑视图”：隐藏 `AR-PACKAGES`、`ELEMENTS`、`SHORT-NAME` 等包装节点，直接展示包、可标识对象和引用关系。

## 功能

- **逻辑 ARXML 视图**：默认隐藏 `AR-PACKAGES`、`ELEMENTS`、`PORTS`、`SHORT-NAME` 等结构噪音，把包和可标识对象直接展开成树。
- **原始 XML 视图**：按 `v` 在逻辑视图和原始 XML 树之间切换。
- **三种面板模式**：按 `m` 在 双栏 / 仅树 / 仅源码 之间循环。
- **多文件 / 目录加载**：目录会递归扫描 `*.arxml`，所有文件共享一个索引。
- **跨文件引用解析**：`PROVIDED-INTERFACE-TREF`、`TARGET-DATA-PROTOTYPE-REF` 等引用会解析到目标节点，即使目标在另一个 ARXML 文件里。
- **ARXML `BASE` 相对引用**：支持
  `<COMPU-METHOD-REF DEST="COMPU-METHOD" BASE="CompuMethods">A1</...>`
  这种写法，会根据所在包 `REFERENCE-BASES` 中的 `PACKAGE-REF` 解析成绝对路径。
- **引用跳转与历史**：选中引用按 `r` 或 `Enter` 跳转，按 `b` 返回上一个位置。
- **损坏引用诊断**：未解析引用在树中显示为红色 `✗`；`i` 查看总览；`--check` 可无界面检查并在存在损坏引用时返回非零退出码。
- **搜索过滤**：按名称、SHORT-NAME、AUTOSAR 路径、文本值、属性或引用路径过滤。
- **详情面板**：显示 AUTOSAR 路径、文件、DEST、UUID、引用目标、子树引用统计，以及带语法高亮的 XML 源码。
- **UTF-8 / UTF-16**：支持 BOM 和 UTF-16 编码的 ARXML。
- **鼠标操作**：点击行首的 `▸` / `▾` 展开或折叠，点击其它位置选中，滚轮滚动页面（不改变选中项）。

## 构建与运行

```bash
cargo build --release
cargo run --release -- tests/data/arxml/demo
```

也可以安装到 `PATH`：

```bash
cargo install --path .
arotree tests/data/arxml/demo
```

打开官方 AUTOSAR 示例：

```bash
arotree tests/data/arxml/autosar/AUTOSAR_WorkflowExample
arotree tests/data/arxml/autosar/AUTOSAR_CP_EXP_ModelingShowCases
```

同时打开多个文件或目录，引用会跨文件解析：

```bash
arotree tests/data/arxml/demo/Demo.arxml tests/data/arxml/demo/DemoTypes.arxml
```

无界面检查引用：

```bash
arotree --check tests/data/arxml/demo
arotree --check tests/data/arxml/autosar/AUTOSAR_WorkflowExample
```

### 命令行参数

```text
Usage: arotree [OPTIONS] <PATH>...

Arguments:
  <PATH>...  ARXML files or directories to open

Options:
      --xml               Start in the raw XML tree
      --vertical          Stack the tree and details panes vertically
      --tree-size <N>     Tree pane percentage (20-80) [default: 45]
      --check             Check references, print a report and exit
  -h, --help              Print help
  -V, --version           Print version
```

## 快捷键

| 按键 | 功能 |
| --- | --- |
| `↑` / `k`, `↓` / `j` | 上下移动 |
| `←` / `h` | 折叠当前节点；已折叠时跳到父节点 |
| `→` / `l` | 展开当前节点；已展开时进入第一个子节点 |
| `Enter` / `Space` | 展开/折叠；在引用节点上 `Enter` 直接跳转 |
| `PgUp` / `PgDn` | 滚动视图翻页（不移动选中项） |
| `g` / `Home`, `G` / `End` | 第一个 / 最后一个节点 |
| `e` / `c` | 全部展开 / 全部折叠 |
| `p` | 跳到父节点 |
| `r` | 跟随当前引用 |
| `b` | 返回上一个跳转位置 |
| `v` | 切换逻辑 ARXML / 原始 XML 视图 |
| `f` / `/` | 打开搜索过滤 |
| `Tab` | 切换树 / 详情焦点（双栏模式下） |
| `m` | 切换 双栏 / 仅树 / 仅源码 |
| `s` | 切换左右分栏 / 上下分栏（双栏模式下） |
| `+` / `-` | 调整树面板比例 |
| `i` | 模型总览、文件统计、损坏引用列表 |
| `?` | 帮助 |
| `q` / `Ctrl+C` | 退出 |

过滤输入框中：`Enter` 应用过滤并回到树，`Esc` 清除过滤，`Ctrl+U` 清空查询。

> 树面板的鼠标滚轮和 `PgUp` / `PgDn` 只滚动视口，不改变当前选中项；方向键、`Home` / `End` 等才会移动选中项。选中项路径始终显示在底部状态栏。
>
> 鼠标操作：点击行首的 `▸` / `▾` 展开/折叠该节点，点击行的其它位置选中节点，滚轮滚动视口。

## 示例数据

示例数据位于 `tests/data/arxml/`：

```text
tests/data/arxml/
├── autosar/      # 官方 AUTOSAR Modeling Show Cases / Workflow Example
├── bases/        # BASE / REFERENCE-BASES 相对引用测试样例
├── cantools/     # cantools 测试用 ARXML（MIT）
├── comspec/      # SWC 端口 ComSpec 层级测试样例
├── demo/         # 本项目自带的门控示例，包含跨文件引用
├── matlab/       # MATLAB System Composer 生成的 ARXML 样例
└── telehan/      # AUTOSAR 3 风格示例（MIT）
```

说明与来源见 [`tests/data/arxml/README.md`](tests/data/arxml/README.md)。官方 AUTOSAR 材料的版权和免责声明保留在各自目录的 `_disclaimer.txt` 中。

> 提示：`AUTOSAR_WorkflowExample` 中的 2,525 个引用可以全部解析（包括 `BASE` 相对引用）。`AUTOSAR_CP_EXP_ModelingShowCases` 中部分 `DEFINITION-REF` 指向示例包未包含的 `/AUTOSAR/EcucDefs/...` 标准定义，`--check` 会把它们列为未解析引用，这是预期行为。

## 代码结构

```text
src/
├── arxml.rs   # XML -> 节点 arena，AUTOSAR 路径、BASE 解析、全局引用索引
├── app.rs     # 树状态、过滤、引用跳转、详情文本、弹窗
├── ui.rs      # ratatui 布局、树/详情/过滤/弹窗绘制
├── theme.rs   # 颜色主题
├── lib.rs
└── main.rs    # clap 命令行入口与 --check
tests/
├── data/arxml/
└── ...
```

## 与 otree 的关系

`arotree` 的交互方式参考了 otree（树 + 数据面板、过滤、帮助、鼠标操作等），但数据模型和显示逻辑是针对 ARXML 重新实现的：

- otree 把 XML 展平成 `serde_json::Value`，重复标签会合并成数组，丢失原始元素身份；
- `arotree` 使用节点 arena 保留每个 XML 元素的父子关系、属性、`SHORT-NAME` 和 AUTOSAR 路径，因此可以精确地跳转引用；
- `arotree` 支持多文件全局索引和 AUTOSAR `BASE`/`REFERENCE-BASES` 语义。

otree 使用 MIT 许可证，感谢其交互设计。

## License

MIT
