# SMCL — Schale Minecraft Launcher

> 用 **Rust + egui** 和DeepSeek重写并重新设计前端（Blue Archive 风格）的 Minecraft 启动器。
> 单一可执行文件、跨平台、无运行时依赖，release 体积约 **9.8 MB**。

原项目是基于 .NET 10 + Avalonia 的框架依赖部署版本（需要用户自备 .NET 运行时）。
本次重写保留全部业务语义（配置格式、实例目录约定、下载/安装/启动流程、Modrinth 交互），
把 UI 层换成自绘的中英混排界面，并按 `ba-frontend-style` 技能统一了配色、按钮、卡片、
设置外壳与弹窗结构。

> 支持离线账户（可换本地皮肤）、外置登录（LittleSkin / Yggdrasil）与**正版 Microsoft 登录**
> （OAuth2 授权码 + PKCE，浏览器授权，本地回环收回调）。启动器本身不附带游戏，
> Minecraft 需要用户自行安装或通过「下载」页安装。

---

## 界面预览

| 主页 | 设置 |
| --- | --- |
| ![主页](docs/screenshots/home.png) | ![设置](docs/screenshots/settings.png) |

| 下载 | 实例模组 |
| --- | --- |
| ![下载](docs/screenshots/download.png) | ![实例模组](docs/screenshots/instance-mods.png) |

| 资源下载（模组 / 资源包 / 光影） | 整合包浏览与安装 |
| --- | --- |
| ![资源下载](docs/screenshots/mods.png) | ![整合包](docs/screenshots/modpack-browser.png) |

| 账户 | 登录 |
| --- | --- |
| ![账户](docs/screenshots/accounts.png) | ![登录](docs/screenshots/login.png) |

| 存档管理与备份 | 崩溃诊断 |
| --- | --- |
| ![存档](docs/screenshots/worlds.png) | ![诊断](docs/screenshots/diagnose.png) |

| Java 运行时下载 | 整合包导入 |
| --- | --- |
| ![Java](docs/screenshots/java.png) | ![整合包](docs/screenshots/modpack.png) |

| 资源包管理 | 导入的整合包已进入游戏 |
| --- | --- |
| ![资源包](docs/screenshots/resources.png) | ![整合包运行](docs/screenshots/modpack-running.png) |

| 点击光效与鼠标拖尾（窗口内任意位置） |
| --- |
| ![点击光效与拖尾](docs/screenshots/click-effect.png) |



## 为什么选 Rust + egui

| 目标 | 做法 |
| --- | --- |
| 打包体积小 | 静态链接单文件，无 JIT/运行时/WebView；release `opt-level="z" + LTO + strip + panic=abort` |
| 跨平台 | Windows / Linux / macOS 同一套代码；Linux 同时支持 Wayland 与 X11 |
| 界面可控 | 所有 BA 元素（斜切按钮、卡片青边、弹窗标题带、几何呼吸背景）由自绘几何完成，不依赖图片素材 |
| 体积约束下的中文显示 | 内嵌 1.3 MB 的 TrueType 中文子集 + 运行时优先使用系统 TrueType 中文字体 |

依赖刻意保持精简：`eframe/egui`（绘制）、`ureq + rustls`（HTTP，阻塞式，无线程池框架）、
`serde_json`（JSON）、`zip`（natives/模组内 `fabric.mod.json`）、`sha1`/`md5`（校验与离线 UUID）、
`image`（仅 PNG 图标解码）、`chrono`（本地时间）。

---

## 下载（GitHub Release）

最新发布：<https://github.com/xlhmamc/SMCL/releases/latest>

`v*` 标签会触发 `.github/workflows/release.yml`，在 GitHub Actions 上分别构建并发布：

| 平台 | 产物 | 说明 |
| --- | --- | --- |
| Linux x86_64 | `smcl-linux-x86_64.tar.gz` | 需要 glibc 2.35+，X11 / Wayland 均可（构建于 ubuntu-22.04） |
| Windows x86_64 | `smcl-windows-x86_64.zip` | 静态链接 CRT，解压即用 |
| macOS Apple Silicon | `smcl-macos-aarch64.tar.gz` | M 系列；Intel Mac 可本地 `cargo build --release` |

每个包都带 `.sha256`。工作流同时支持 `workflow_dispatch` 手动触发。
实测：v0.3.0 三个平台均构建成功，Linux 包下载后可直接运行 `smcl --probe-manifest`，SHA256 与发布件一致。

## 构建与运行

```bash
# 需要 Rust 1.85+（开发使用 1.96.1）
cargo build --release
./target/release/smcl
```

产物：

| 平台 | 文件 |
| --- | --- |
| Linux | `target/release/smcl`（约 8.3 MB，glibc 动态链接；无 .NET/Qt/WebKit 依赖） |
| Windows | `target/release/smcl.exe` |
| macOS | `target/release/smcl` |

运行期依赖只有：系统图形栈（OpenGL 3.0+ 或 GLES）、一个 Java 运行时（启动游戏用，可在设置里指定）。

### 目录约定（与原版一致）

| 路径 | 说明 |
| --- | --- |
| `<启动器目录>/config.json` | 全局配置，字段名与原版 PascalCase 完全一致，可直接沿用旧配置；`MinecraftRoot` 为当前目录，`MinecraftRoots` 保存已登记的多个游戏根目录 |
| `<启动器目录>/smcl-latest.log` | 主日志（滚动覆盖） |
| `<启动器目录>/logs/forge-install.log` | Forge 安装 / 下载诊断日志（超过 5 MB 轮转） |
| `<游戏根>/versions/<实例>/` | 实例目录；`instance_settings.json` 保存该实例的独立内存/JVM/游戏参数 |
| `<游戏根>/cache/mod_icons/` | 模组图标缓存（按 jar 的 SHA1） |

---

## 功能对照

| 能力 | 状态 | 说明 |
| --- | --- | --- |
| 离线账户（含标准 v3 离线 UUID） | ✅ | `MD5("OfflinePlayer:"+name)` 后强制 v3 位，与服务端离线验证一致 |
| 外置登录（LittleSkin / Yggdrasil） | ✅ | 新增密码掩码输入与错误提示；令牌仅用于本次会话配置 |
| **正版（Microsoft）登录** | ✅ | 授权码 + PKCE（本地回环 `127.0.0.1:0` + `system::open_url` 拉起浏览器）；令牌链 `authorize → token → user.auth.xboxlive.com → xsts.auth.xboxlive.com → login_with_xbox → entitlements/mcstore → minecraft/profile`；XSTS 错误码（无 Xbox 档案 / 未成年 / 地区 / 成人验证）与「未购买游戏」「无档案名」分别给出中文提示；写 `RefreshToken` / `TokenExpiresAt` 到 `config.json`；启动前 5 分钟内自动静默续期（失败则中止启动并提示重新登录）；正版皮肤取档案里 `state=ACTIVE` 的 `skins[].url` 作为头像 |
| **离线账户换皮肤** | ✅ | 账户行「皮肤」→ 内置 PNG 选择器（64×64 / 64×32 / 整数倍高清）；写入 `SkinPath`，头像立即换成皮肤头部（基础层 + 帽子层 alpha 叠加） |
| **皮肤头像** | ✅ | 离线账户读本地皮肤，外置账户拉 `sessionserver/session/minecraft/profile/<uuid>` 的 `textures.SKIN.url` 并缓存到 `<数据目录>/skins/<uuid>.png`；顶栏胶囊、账户列表、主页入口卡统一用头部贴图，取不到才退回字母头像 |
| **离线皮肤进游戏** | ✅ | 启动/应用时写入 `CustomSkinLoader/LocalSkin/skins/<用户名>.png` + `CustomSkinLoader.json`（LocalSkin 本地加载器），mods 里没有就按实例的 MC 版本 + 加载器从 Modrinth 装 `CustomSkinLoader`（Forge/NeoForge 选 ForgeV2、Fabric/Quilt 选 Fabric 构建），并缓存到 `<数据目录>/cache/`；实测 1.20.1 Forge 进世界后角色即为自定义皮肤 |
| 外置登录皮肤进游戏 | ⚠️ | 未注入 authlib-injector，外置账户的皮肤靠上面的本地皮肤通道带入游戏（原版实例不写文件、静默跳过） |
| 版本扫描（含隐藏继承原版） | ✅ | 识别 `inheritsFrom`，默认隐藏被加载器依赖的原版目录 |
| 多游戏根目录 | ✅ | 设置页可添加、切换、重新扫描多个 `.minecraft` 目录；移除只从 SMCL 列表中移除，不删除磁盘文件 |
| HMCL 实例资源搜索 | ✅ | 从合并版本 JSON 的 `patches` 读取 Minecraft 版本与加载器，不把 `1.20.1-Fabric` 等实例名当作版本号。切换根目录或目标实例时保留关键词，自动从第一页重新搜索。 |
| Java 自动发现 | ✅ | PATH、JAVA_HOME/JDK_HOME、各启动器 runtime、常见 JDK 目录；显示版本与路径 |
| 原版安装 | ✅ | 版本 JSON → 客户端 Jar → 依赖库 → natives 分类包 → 资源索引与 objects，全部 SHA1 校验 |
| Fabric 安装 | ✅ | profile JSON 改写 id、按 Maven 路径下载依赖库 |
| Fabric API 自动安装 | ✅ | 读取 jar 内 `fabric.mod.json`（含 `META-INF/jars/*.jar` 嵌套子模块）判断 `fabricloader` 约束，从新到旧挑兼容版本 |
| Forge 安装 | ✅ | 下载安装器（BMCLAPI/official 互备、PK 魔数校验）→ 补 `launcher_profiles.json` → 静默 `--installClient` → 检测/重命名实例 → 安装后校验 |
| **NeoForge 安装** | ✅ | 下载页新增 NeoForge 加载器：版本列表来自 BMCLAPI `neoforge/list/{mc}`，失败回退官方 maven metadata（1.20.1 走 `net.neoforged:forge` 分组）；安装器会先 `--help` 校验是否支持静默客户端安装，再执行安装、检测目录并校验 |
| **Quilt 安装** | ✅ | 下载页新增 Quilt 加载器：版本列表来自 `meta.quiltmc.org/v3`（按核心版本 + 预发布规则排序），拉取 profile JSON 安装 `quilt-loader` / `hashed` / `intermediary` 等依赖库；BMCLAPI 源下优先走 `/maven` 镜像；整合包导入/导出与实例检测全链路支持 Quilt |
| 实例重命名 / 原版别名实例 | ✅ | 目录 + JSON + 内部 id 同步改名；别名实例复用原版文件，不复制 Jar |
| 模组管理（启用/禁用/删除/图标） | ✅ | 通过 `.jar` ↔ `.jar.disabled` 切换；图标按 SHA1 从 Modrinth 反查并缓存 |
| Modrinth 搜索 / 分页 / 版本分组 / 依赖递归安装 | ✅ | 已装项目通过 `version_files` 批量识别，避免重复下载前置 |
| 控制台日志（着色、精简模式、落盘） | ✅ | 浅色日志面板 + 语义色文字；精简模式只显示游戏输出 |
| 版本隔离 / 内存 / JVM 参数 / 游戏参数 | ✅ | 全局与实例两级，实例设置可覆盖全局 |
| 启动后行为（保留/隐藏/退出启动器） | ✅ | 隐藏使用 `ViewportCommand::Visible(false)`，游戏退出后恢复 |
| 更新检查（启动器本体） | ⛔ | 配置项保留但无更新器；「启动时预取版本清单」控制下载页列表的预加载 |
| **实例完整性检查 / 修复** | ✅ | 核对客户端 Jar、依赖库、原生库、资源索引与资源对象，缺失项一键补齐（参考 HMCL 的检查思路） |
| **模组更新检查** | ✅ | 本地 jar 的 SHA1 → Modrinth 版本比对，逐条或批量更新，保留禁用状态；不在 Modrinth 收录范围内的模组自动跳过并统计，检查过程显示阶段与百分比进度条 |
| **存档管理** | ✅ | 解析 level.dat（内置最小 NBT 读取器）显示名称/模式/版本/最后游玩，支持单条与全部备份为 zip、删除 |
| **崩溃诊断** | ✅ | 读取最新 crash-report / latest.log，按 13 类特征给出中文建议与证据行 |
| **导出启动脚本** | ✅ | 用当前参数生成 `.sh`（755）或 `.bat`，便于脚本化启动 |
| **资源下载（模组/资源包/光影）** | ✅ | 「下载 → 资源」页用三张选择卡切换类型：模组装到 mods/ 并自动补前置，资源包装到 resourcepacks/，光影装到 shaderpacks/（提示需 Iris/OptiFine）；检索按 project_type + 游戏版本 + 加载器过滤 |
| **整合包浏览与安装** | ✅ | 独立「整合包」页签：按 project_type:modpack 检索（不按版本过滤），详情里选版本即可一键下载并导入为新实例；也可直接导入本地 `.mrpack` |
| **整合包（.mrpack）** | ✅ | 导入：自动装基础版本 + 加载器（Fabric/Quilt/Forge/NeoForge）→ 下载清单文件 → 展开 overrides；导出：Modrinth 可识别的 jar 作为远程引用，其余写入 overrides |
| **全局下载进度** | ✅ | `services/progress.rs` 统一追踪所有后台任务：HTTP 流式下载按字节上报（含 Range 分片回退/重试回滚）、多文件队列按总字节或文件数推进；顶栏底线、下载页、整合包导入弹窗、模组详情弹窗、实例模组更新与 Java 页均显示百分比/阶段标签，无总长度时显示流动动画 |
| **Java 运行时下载** | ✅ | Adoptium Temurin：按版本/系统/架构查询 → 下载（SHA256 校验）→ 解压到 runtime/ → 自动设为当前 Java |
| **资源包 / 光影管理** | ✅ | 实例页「资源包」页签：启用/禁用（`.disabled`）、删除、打开目录 |
| **实例删除 / 复制** | ✅ | 复制含存档与模组（跳过日志/natives/备份）；删除前二次确认 |
| **实例图标** | ✅ | 自动读取实例目录的 `icon.png`，显示在实例页标题与列表 |
| **JVM 预设 / 窗口参数** | ✅ | G1GC / ZGC / 仅默认 / 自定义；窗口提供 854×480 / 1280×720 / 1920×1080 预设与自定义宽高（两个输入框统一宽高与基线），全屏开关直写启动参数 |
| **拖拽安装** | ✅ | 文件拖到窗口：`.mrpack` 导入整合包、`.jar` 放入 mods、`.zip` 放入 resourcepacks；悬停时显示「松开以安装」提示层 |
| **下载源测速** | ✅ | 三源并行拉取清单比较耗时，可一键切换最快源 |
| **更多设置项** | ✅ | 设置页扩为四类：全局游戏 / 启动器 / 网络与下载 / 关于与更新（详见下节） |
| **崩溃后自动诊断** | ✅ | 异常退出码自动触发诊断并提示 |

| Java 页签 | ✅ | 列出本地 Java，并可从 Adoptium 下载 Temurin 运行时 |

---

## 前端改造（Blue Archive 风格）

设计入口集中在三处，便于继续调整：

| 文件 | 职责 |
| --- | --- |
| `src/theme.rs` | 色板、字号、圆角、字体安装、egui 全局 `Visuals`（输入框/下拉/滚动条的 BA 化） |
| `src/widgets.rs` | 按钮、勾选、开关、圆形单选、滑杆、输入框、列表行、分类侧栏、弹窗外壳、底部导航图标 |
| `src/paint.rs` | 斜切几何、BA 背景层、卡片装饰、弹窗拼片 |
| `src/fx.rs` | 点击光效与鼠标拖尾：蓝盘 + 双弧环 + 三角碎片 + 300 ms 拖尾，按 `ba-click-fx` 的参数与曲线绘制 |

### 配色与按钮

- 藏青文字 `#2D4664`、深蓝结构 `#2D4C72`、青蓝 `#72DAFF`、浅蓝底 `#EAF4FF`、黄 `#FFD340`。
- **按钮填充只有四种**：青蓝（主操作）/ 浅蓝（次操作）/ 白 / 黄（确认与「启动」）。
  藏青、深蓝只用于文字、描边、结构与底栏；错误只用文字与描边表达，没有红色按钮。
- 斜角：入口卡与「启动」按钮 30°，通用按钮 10°，工具栏/密集区用平直 0°；
  斜角只作用于背景几何，文字与命中区域始终正立。
- 按下反馈：167 ms 内缩到 0.95（来自参考关键帧），悬停提亮，禁用保留可读性。
- 列表行采用平直圆角条 + 左侧细青边（选中态转为实青），避免把所有区域都做成斜卡。

### 设置页

设置页使用参考结构：**浅蓝分类侧栏（`#C5EAFB`）+ 白色选中项 + 浅灰内框 + 白色选项组**，
组标题前有 3px 青竖线、下方虚线分隔，说明条为浅蓝底；圆形单选保留「白环 + 青蓝渐变中心」。
弹窗（目录选择、重命名、外置登录、确认、模组详情）共用同一外壳：暗遮罩、
左侧渐淡三角标题带、居中藏青标题 + 黄色短线、右侧无框藏青关闭叉、独立滚动内容区、固定 footer。

### 这一轮的美化与新增

| 区域 | 改动 |
| --- | --- |
| 顶栏 | 品牌标志 + 分隔线 + **当前栏目标题**（黄色短线）+ 版本徽标 + **账户胶囊**（头像、类型、下拉指示） |
| 入口卡 | 账户头像与类型、实例名、三项统计（运行时 / 内存 / 实例·模组）、带播放图标的 30° 黄色启动按钮 |
| 运行态 | 脉冲圆点 + `mm:ss` 计时 + **结束进程**（真实 kill 子进程，等待线程回传退出码） |
| 启动检查 | 新增 5 项检查清单（Java / 账户 / 实例文件 / 内存 / 模组兼容），逐项状态点、说明与点击跳转 |
| 控制台 | **过滤输入、跟随开关、仅游戏、复制到剪贴板、清空、打开日志目录**；按行数与宽度缓存排版结果 |
| 下载 · 版本 | 「全部版本 / 仅未安装」筛选 chip、已安装徽标、列表高度自适应、进度条带百分比与阶段标签 |
| 下载 · 模组 | 「下载量 / 最近更新」分段排序、已安装徽标、加载旋转指示器、空结果时的小图案点缀 |
| 账户 | 每行头像（有皮肤用皮肤头部，否则按名称散列取色）、`当前` 徽标；离线账户有「皮肤」按钮（PNG 选择器），外置账户有「刷新皮肤」；空状态插画与离线 UUID 说明 |
| 实例 | 标题前增加实例标识块（白底圆角 + 方块图标），面板统一铺满宽度 |
| 反馈 | 提示条加青色勾选徽标、白字重排；按钮悬停上浮 1px、列表行悬停投影 |
| 交互 | **窗口尺寸记忆**；快捷键 `F5` 刷新、`Ctrl+L` 启动、`Ctrl+1~4` 切页 |

健壮性与性能：

- Modrinth 搜索/项目查询统一走「官方 ↔ MCIM 镜像」双源回退：自动模式给官方 4 秒短超时，超时后切换镜像并冷却 180 秒；
- Modrinth 文件下载支持自定义 CDN 加速前缀（替换 `cdn.modrinth.com`），大文件自动按 Range 多路并行分片（默认 12 路，单连接限速约 25 KB/s → 实测 120–730 KB/s）；
- 搜索图标启用 WebP 解码（Modrinth 图标为 `.webp`）；
- 版本清单同样**重试 + 回退官方源**，避免镜像抖色导致下载页空白；
- 控制台的 `LayoutJob` 由「每帧重建 600 行」改为**按 (行数, 过滤词, 宽度) 缓存**；
- 入口卡的 Java 版本只读扫描缓存，不再在 UI 线程同步执行 `java -version`；
- 「减少动态效果」现在同时关闭背景呼吸、按下缩放、按钮悬停上浮、弹窗入场与光效。

### 参考 HMCL 新增的功能（本轮）

功能取舍以「能复用现有下载/模组管线」为准，全部沿用 BA 界面：

| 功能 | 实现要点 |
| --- | --- |
| 完整性检查 / 修复 | `services/integrity.rs`：沿 `inheritsFrom` 链核对客户端 Jar、`libraries`（含 natives classifiers）、资源索引与全部 objects；Jar/库做 SHA1 校验，资源对象只查存在性以保证速度。缺 URL 的条目单独记录为「不可修复」提示，不生成空请求。 |
| 模组更新检查 | `services/updates.rs`：按本地模组逐条计算 SHA1 → 分批 `POST /version_files` 反查已装版本（未命中 Modrinth 的直接跳过并计数）→ `project/{id}/version` 取最新兼容版本（同项目缓存去重）→ 逐条/批量下载替换；禁用中的 jar 以 `.disabled` 保留状态；哈希、索引查询、版本比对阶段接入全局进度条。 |
| 存档管理 | `services/nbt.rs` + `services/worlds.rs`：最小 NBT 读取器（gzip 自动识别）解析 `level.dat` 的 LevelName / GameType / LastPlayed / Version，读取 `icon.png`；备份用 zip 写入 `backups/<时间戳>_<目录>.zip`。 |
| 崩溃诊断 | `services/crash.rs`：内置 13 条规则（内存不足、Java 过低、GL 驱动、重复模组、依赖缺失、核心文件被改、Fabric entrypoint 崩溃等），取最新报告尾部 2 MB 匹配并附证据行。 |
| 导出启动脚本 | `services/script.rs`：把 `launch::build` 的结果写成带引号转义的脚本，Unix 附可执行位。 |
| 资源包 / 光影 | Modrinth 搜索按 `project_type:mod|resourcepack|shader` 过滤；安装目录随类型切换，资源包/光影跳过依赖解析。 |

本轮继续对标 HMCL 补齐：

| 功能 | 实现要点 |
| --- | --- |
| NeoForge | 版本列表双源（BMCLAPI 列表带安装器直链 → 官方 maven metadata 回退）；1.20.1 的 NeoForge 仍在 `net.neoforged:forge` 分组，安装器 URL 与目录名（`1.20.1-forge-47.x`）都做了兼容；安装前用 `java -jar installer --help` 校验是否支持 `--installClient`，镜像若给出旧构建会自动换源。 |
| 整合包导入 | `services/modpack.rs`：解析 `modrinth.index.json`，按 `dependencies` 判定原版/Fabric/Quilt/Forge/NeoForge；基础版本缺失时先安装；逐个文件校验 SHA1；`overrides/` 先写、`client-overrides/` 覆盖；实例名冲突自动加序号，路径穿越条目直接跳过。 |
| 整合包导出 | 遍历实例目录（排除 saves/logs/backups/natives/版本文件），对每个 jar 做 SHA1 → Modrinth `version_files` 命中则写成远程引用（含 sha1/sha512/下载地址/大小），未命中的与配置、资源包一起写入 `overrides/`。 |
| Java 下载 | `services/java_dl.rs`：Adoptium v3 assets API → 按 OS/架构取 jdk → 下载并做 SHA256 → tar.gz（`tar` crate）或 zip 解压并去掉顶层目录 → 定位 `bin/java`。macOS 兼容 `Contents/Home/bin/java`。 |
| 资源管理 | `mods::list_resources` 统一处理任意扩展名的启用/禁用；资源包/光影页签复用同一行样式与确认弹窗。 |
| 实例复制/删除 | 复制时递归拷贝并跳过日志、natives、备份，JSON `id` 同步改写；删除为整目录删除，确认弹窗明确提示存档会一起删除。 |
| 损坏文件预检 | 启动前检查客户端 Jar 与所有启用模组的 zip 结构，损坏时在控制台给出文件名与修复入口；诊断规则新增「jar 文件损坏」。 |

仍未纳入：authlib-injector 注入（LittleSkin 的皮肤目前走本地皮肤通道带入游戏）、WebDAV/云同步、Terracotta 联机、
`servers.dat` 可视化编辑、启动器自更新、CurseForge/MultiMC 格式整合包（仅 Modrinth `.mrpack`）。

### 设置项（对齐 HMCL）

设置页沿用「浅蓝分类侧栏 + 白色选项组」结构，分四类：

| 分类 | 设置项 |
| --- | --- |
| 全局游戏设置 | 版本隔离、隐藏被加载器依赖的原版、游戏根目录（浏览/打开/重新扫描）、最大内存（滑杆 + **自动建议** 按物理内存一半）、全局 JVM 参数、**按实例推荐自动选择 Java**、重新扫描 Java / 打开 runtime、**启动命令预览**（只读完整命令 + 一键复制） |
| 启动器设置 | 启动后行为（保持/隐藏/退出）、启动时回到控制台、精简日志、**界面缩放**（80%–150%，即时生效）、**点击光效与拖尾**（窗口内任意位置，独立开关）、减少动态效果、**控制台保留行数**、**日志文件保留**（永久/3/7/30 天 + 立即清理）、启动时预取版本清单 |
| 网络与下载 | 下载源、**下载源测速**（并行比较耗时并一键切换）、**版本清单来源**（跟随下载源 / BMCLAPI / MCBBS / 官方）、**Modrinth 源**（自动 / 仅官方 / 镜像优先 MCIM，含 **Modrinth 测速**）、**自定义文件加速前缀**、最大并发（+ **按 CPU 自动**，同时决定分片数）、**下载限速**（KB/s，0=不限，对版本/依赖/资源/模组同时生效）、**HTTP/HTTPS/SOCKS 代理**（应用后即时重建连接池） |
| 关于与更新 | 版本号、**检查启动器更新**（GitHub Release 比对，自动检查开关）、打开 Release / 项目主页、配置与日志路径及打开按钮、许可证与反馈入口 |

实现要点：代理与限速在 `services/http.rs` 里以可重建的 ureq Agent 实现（改设置即时生效，无需重启）；
更新检查走 GitHub API 比较语义版本；界面缩放调用 `set_zoom_factor`；日志保留在启动时按天数清理。

### 背景与动效

- 背景为程序化绘制：天蓝渐变 + 网格 + 交点十字 + 细点 + 透视网格 + 宽斜亮带 +
  两层几何亮块，透明度按 `0.2 ↔ 0.5`、1.25 秒单程反相往返（对应参考的 TweenAlpha 参数），
  只动背景，正文与卡片不参与。
- 底部导航为 BA 默认形式：白底半透明、顶部青线、自绘蓝白浮雕图标、藏青标签、黄色选中线，
  栏尾放 4 个低对比小图案（△ × ＋ ○）与本地时间。
- 主标题标志由技能指定的 `nulla2011/bluearchive-logo` 生成器导出（`assets/brand/smcl-logo.png`），
  全程序仅在顶栏出现一次，其他位置不再复制。
- 点击光效按上游 `ba-click-fx` v1.3.9（CialloKing）的合成结构与默认参数重绘，**窗口内任意位置**
  按下鼠标左键都会触发（不只是按钮）：蓝盘 200 ms（尺寸按 `sizeKeys` 0.33→0.72→1，白色 → `#4CA7FF`
  在 12% 处完成过渡，11% 后线性消退）、两圈独立随机的断环 600 ms（半径 `0.12–0.14 × 540 × 1.0636684`、
  环宽 5.99% 半径、逆时针、角速度 `11.17×` 倍率、白色 → `#4BA7FF`，`dissolveKeys` 驱动可见弧长先收后展）、
  4 枚三角碎片 600–700 ms（`0.3–0.4 × 166.3 px/s` 外抛、`0.1–0.2` 起始尺寸、上/下两帧贴图、
  alpha 在 0.288/0.365/0.471/0.574/0.668/0.756/0.853 处交替闪烁）。
  **鼠标拖尾** 300 ms（TrailRenderer：带宽 `0.005 × 540` ≈ 2.7 px、抽点间距 5.4 px、外发光 9 px，
  颜色从旧端的暗蓝过渡到新端的 `#00A8FF`，最旧的 25% 完全透明、之后 smootherstep 升满，
  带 1.4 px 羽化边的自绘 ribbon），按住左键拖动时全亮、纯悬停移动时半亮。
  上游半径按 1080p 全屏画面给值，桌面窗口里偏大，这里整体乘 **0.70** 系数
  （盘 ≈46 px、环 39–45 px、碎片 12–24 px，均随窗口高度缩放）。
  绘制在 `Order::Tooltip` 图层，因此弹窗之上同样可见；不拦截输入、不抢焦点，
  同一时刻最多保留 16 次爆点，生命周期结束后自动停帧。
  「减少动态效果」会同时关闭背景呼吸、弹窗入场位移与点击光效；启动器设置里另有独立开关
  「点击光效（窗口内任意位置）」，关闭时立即清空已有爆点。
- 参考截图里的贴图（Scenario_Bg / Common_Top_Menu_Bg / Popup_Img_Deco 等）在本项目中
  用几何绘制近似，没有复制游戏原始素材；这是刻意的体积与授权取舍，详见「限制」。

---

## 相比原版修复/改进的问题

1. **natives 收集**：原版启动前会扫描 `*natives-<os>*.jar` 并硬编码过滤 `3.3.1`，遇到新版本会漏解压；
   现在完全按版本 JSON 的 `natives`/`classifiers` 与前缀规则解析，缺失时按镜像补齐，启动前重建目录。
2. **资源索引继承**：`assetIndex` 只写在父版本时会被漏读（原版亦有此问题），现已两级读取。
3. **下载健壮性**：单文件重试 3 次并回退官方源，新增 45 秒单次读取超时；实测镜像偶发断连不再拖住整批下载。
4. **下载页结构**：原来「模组 / 材质包」两个页签各自为政，现在整合为「资源」（模组/资源包/光影三种类型卡片）与「整合包」两个页签，安装目标目录、按钮文案、空状态都随类型变化。
5. **输入框尺寸**：`field_sized` 之前只在子 UI 上设了最大宽度，内部 `TextEdit` 仍会撑满剩余宽度，导致「宽 / 高」两个框换行且高度不一致；现在按固定矩形分配（`field_fixed`），同行输入框宽度、高度、基线完全一致。
6. **facets 拼接**：重构时一度把 `project_type` 与 `versions` 拼进同一个数组，导致 Modrinth 返回空结果/500；现按「每组一个数组」的规则生成，并用真实检索验证（模组 18 503、资源包 18 523、光影 724、整合包 19 388）。
7. **列表行文字溢出**：结果行的「作者 / 下载量」在不同字体（如 Windows 微软雅黑行高更大）或窄窗口下会被挤出卡片。
   现在行高按当前字体实测行高计算（`widgets::line_height`），标题/简介用单行省略（`widgets::ellipsized`）避免换行撑高，
   资源、模组、存档、资源包四类列表都统一到这套规则；结果列表改为填满页面剩余高度。
8. **UI 渲染线程唤醒**：egui 是反应式重绘，后台任务完成后主动 `request_repaint()`，
   修复了「版本清单加载完成但界面不刷新」的问题。
5. **实例重命名**：目录、JSON 文件名、`id`、当前选中项与实例配置一次性同步，并做失败回滚。
   1.0 修复了一个输入被吞的 bug：弹窗每帧结尾会清空草稿（`acct.editing`），导致输入框每帧被重置回旧实例名，
   确认时永远提示「请输入不同的实例名称」；现在草稿跨帧保留，取消/成功/失败时才清理。
6. **布局溢出**：双列布局按显式矩形分配并裁剪，长路径/长版本名不再把按钮挤出面板；
   下拉框按像素宽度截断（带省略号）。
7. **点击光效死锁**：光效状态存在 `Context::data_mut` 里，早期实现把绘制也放在同一个锁内，
   第一次点击就会卡死界面；现在改为「取状态 → 解锁绘制 → 写回」，并已用真实点击验证粒子与扩散环正常。
8. **窄窗口布局**：入口卡在宽度不足 660px 时把「启动」按钮移到文字块下方，
   实例名与账户/Java/内存摘要不再被按钮压住；双列布局在更窄时自动堆叠为单列。
9. **BA 风格列表自适应**：新增 `panel_fill` 公共容器，实例模组管理与账户列表会自动铺满页面剩余高度；列表内容过多时只在白色面板内部滚动，内容较少时不再在页面下方留下大片背景空白。启用状态不再被误绘制成“选中行”，改由开关与青色边缘表达，减少列表视觉噪声。
10. **单文件发布**：去掉 .NET 运行时依赖，附带的 `config.json` 字段与原版完全相同。

---

## 诊断命令

```bash
smcl --probe <url>                  # 直接 GET 并打印结果（排查镜像/网络）
smcl --probe-modrinth <query> [0|1|2] [prefix]   # Modrinth 搜索与源回退验证
smcl --probe-modrinth-download <project> [mc] [loader] [0|1|2] [prefix]  # 下载首个兼容版本并测速
smcl --probe-manifest [0|1|2]       # 拉取版本清单并统计正式版数量
smcl --probe-launch <实例名>        # 只构建启动参数并打印（不启动游戏）
smcl --install <版本> [0|1|2]       # 命令行安装原版（验证下载管线）
smcl --probe-quilt <mc>             # 列出 Quilt Loader 版本（按新到旧）
smcl --install-quilt <mc> <ver> [root]  # 命令行安装 Quilt 实例
smcl --probe-neoforge <mc>          # 列出 NeoForge 版本（含安装器直链）
smcl --install-neoforge <mc> <ver>  # 命令行安装 NeoForge 实例
smcl --probe-skin <uuid> [server]   # 拉取外置账户皮肤并校验/写出 PNG
smcl --probe-msa [timeout]          # 打印正版授权链接并等待回环回调，跑完整条认证链
SMCL_START_PAGE=download|instance|settings|...   # 启动后直接定位页面（开发/截图用）
SMCL_WINDOW_SIZE=960x640            # 覆盖初始窗口尺寸（窄窗口验收）
```

---

## 验证记录

- 正版登录（v0.4.0）：`cargo test` 16 项（PKCE 对齐 RFC 7636 测试向量、回环回调解析/state 校验/忽略 favicon、
  错误码映射、`login_with_xbox` 403 白名单提示、档案皮肤挑选、本地回环起停）；用真实 Azure 客户端跑通「打开授权页 → 回环收到 code →
  换令牌」，故意投喂假 code 时 Azure 返回的 `AADSTS7000012` 被解析成中文提示并显示在弹窗里；
  取消后后台线程立即退出、不再弹错误提示。已用真实 Microsoft 账户在真机完成完整正版登录并通过账户审核白名单。

- HMCL 外部实例模组搜索（v1.0.1）：读取 HMCL 合并版本 JSON 的 `patches`，正确区分 Minecraft 基础版本与 Fabric/Forge/NeoForge 加载器；切换根目录/目标实例时自动重新搜索，并丢弃过期后台结果。

- Quilt 与全局进度（v1.0.2）：`--install-quilt 1.20.1 0.31.0-beta.9` 安装 11 个依赖库，`--probe-launch` 主类为 `org.quiltmc.loader.impl.launch.knot.KnotClient`；下载页 Quilt 版本列表实测拉到 313 个版本；安装 Sodium 与导入 `progress-test.mrpack` 时进度条按字节推进并正常完成。

- 实例重命名（v1.0.0）：`1.20.1-forge-47.1.84` → `ForgeTest` 真实点击验证：输入框可正常输入、
  确认后目录/JSON 文件名/`id`/`SelectedGameVersion` 同步更新，`inheritsFrom` 与 Forge 库保留，刷新版本列表后名称生效；
  随后在界面上将其改回原名，恢复测试环境。

- 皮肤（v0.3.5）：`--probe-skin 0feb8215…` 从 LittleSkin 取到 2052 字节 64×64 皮肤；账户页两张头像分别显示本地皮肤与皮肤站皮肤；
  离线皮肤写入 `1.20.1-forge-47.1.84` 后启动，CustomSkinLoader 14.28-ForgeV2 加载成功，创造新世界 F5 第三人称确认角色为所换皮肤（写入即生效）；
  Fabric 实例自动选中 `CustomSkinLoader_Fabric-14.28.jar`；原版实例只在日志里提示需要模组加载器。
  注意 CSL 15.x 的 Universal 构建在 Forge 47 上会因 JPMS 包冲突（`module customskinloader exports package net.minecraft.client.renderer`）启动失败，因此固定优先 ForgeV2 / Fabric 构建，Universal 仅兜底。

在 Linux + Xvfb（1440×960）下逐页截图核对，并用真实网络跑通了以下链路：

- 原版安装 `1.7.10`：686 个资源对象 + 客户端 Jar + 29 个依赖库，SHA1 全部校验，natives 解压 6 个 `.so`；
- `--probe-launch 1.7.10`：classpath 30 条（客户端 Jar + 29 库，native 包已排除），主类与 `--assetIndex` 正确；
- `--probe-launch fabric-loader-0.16.9-1.20.1`：正确继承父版本 Jar 与 `assetIndex`，主类取自 Fabric profile；
- Modrinth 搜索/版本分组/依赖解析在真实 API 下返回正常；
- 所有页面与 5 类弹窗在 1180×780 与 960×640 下逐页截图核对，无溢出、无裁切；
- 用 `xdotool` 真实点击验证：导航切换、设置单选项写入 `config.json`、无账户启动的错误日志、
  点击光效（青色三角碎片 + 扩散环）与点击后界面继续响应；本轮又验证了账户胶囊跳转、
  控制台复制提示条、模组分段排序与搜索列表渲染（22 842 条结果 / 1 143 页）；
- 完整性检查：真实 Fabric 1.20.1 实例「已核对 3654 个文件，未发现缺失」；构造的残缺实例能正确定位缺失资源索引；
- 模组更新：Fabric API 0.92.4 被识别为可更新 → 一键更新到 0.92.13+1.20.1，旧文件删除、禁用状态保留，再检查显示已是最新；
- 存档：自造 `level.dat` 被正确解析出「测试世界 · Schale / 1.20.1 / 创造 / 最后游玩时间」，备份产出 `backups/<时间戳>_TestWorld.zip`；
- 崩溃诊断：自造崩溃报告命中「内存不足」与「模组依赖缺失或冲突」两条规则并附带证据行；
- 导出启动脚本：生成 755 的 `.sh`，内容为带引号的 `cd` + `exec java …` 完整命令；
- 资源包：Modrinth 资源包检索 → 安装 → 落在 `resourcepacks/FreshAnimations_v1.11.2_26.1+.zip`；
- 光影：检索（724 个结果）→ 详情选版本 → 安装 → 落在 `shaderpacks/ComplementaryReimagined_r5.10.1.zip`；
- 设置：四个分类全部逐页截图核对；启动命令预览能完整展示 NeoForge 实例的 JVM/classpath/游戏参数并可复制；
  更新检查在 v0.3.1 上返回「当前已是最新版本」；代理/限速/缩放/日志保留改动即时生效；
- NeoForge：`--probe-neoforge 1.20.1` 得到 60 个版本（最新 47.1.84）、`--probe-neoforge 1.21.1` 得到 263 个版本（带 BMCLAPI 安装器直链）；
  `--install-neoforge 1.20.1 47.1.84` 完成安装并校验（mainClass=`cpw.mods.bootstraplauncher.BootstrapLauncher`、34 个库），
  随后启动该实例进入游戏主菜单；过程中发现镜像提供的 1.20.1 安装器是旧构建（只支持 `--installServer`），已加入安装器能力校验并自动改用官方源；
- 整合包在线安装：`Fabulously Optimized` 详情选 `5.2.8 for 1.20.1` → 自动下载 `.mrpack` → 复用已装 1.20.1 与 Fabric 0.14.22 → 52 个文件 + 27 个覆盖文件 → 新实例 `Fabulously Optimized-5.2.8-2`；
- Java 运行时：Adoptium 下载 JDK 8 并解压到 `runtime/temurin-8-linux-x64/bin/java`，实际运行输出
  `openjdk version "1.8.0_514"`；下载源测速得出「Mojang 官方 1072 ms / BMCLAPI 1574 ms / MCBBS 失败」并可一键切换；
- 整合包：导入 `Fabulously Optimized 5.2.8`（Minecraft 1.20.1 + Fabric 0.14.22，52 个文件）→
  Fabric 安装 11 个依赖库 → 49 个模组 + 27 个覆盖文件落盘，实例目录 27 MB；
- **真实启动进程**：release 版点击「启动」后，日志完整输出「构建参数 → 解压 6 个 native →
  classpath 30 条 → 游戏进程已启动 PID=…」，随后捕获游戏 stderr 并以红色显示，
  退出后记录「游戏进程已退出，退出代码: 1」，按钮状态自动回到「启动」。
  该实例（1.7.10 + Java 21）因 `libjinput-linux.so` 为 32 位而崩溃，属于 Java 版本不匹配的环境问题，
  需要 Java 8 才能真正进入游戏。

补充本轮的真机验证：启动 **Fabric 1.20.1** 实例后，游戏在 Xvfb（llvmpipe 软件渲染）下真正进入主菜单——
日志里可见 `Render thread/INFO` 的贴图图集创建、Realms 离线提示与着色器警告，说明 classpath、natives、
资源索引与参数都正确；随后点击「结束进程」，日志依次输出「已请求结束游戏进程」与「游戏进程已退出，退出代码: -1」，
游戏窗口关闭、启动器回到静止态。

**未验证**：进入具体世界（需人工操作）、Windows/macOS 实机运行、Forge 安装器全流程（需要匹配的 Java 与数分钟安装）。
点击光效只做了「可见 + 生命周期 + 不拦截输入」的验证，未逐帧比对上游 shader 的曲线。

---

## 目录结构

```
src/
  main.rs         启动、诊断命令、窗口参数
  app.rs          状态机、事件总线、顶栏 / 底栏 / 背景 / 提示
  theme.rs        色板、字体、egui 全局样式
  widgets.rs      BA 控件套件与弹窗外壳
  paint.rs        斜切几何、背景、装饰
  fx.rs           点击光效（蓝盘/双弧环/三角碎片）与鼠标拖尾
  pages/          home / download / instance / settings / accounts / dialogs
  services/       config / http / download / version / launch / loader / mods / modrinth /
                  java / system / log / auth / skin / msa / fabric_ver / app_info
assets/
  brand/smcl-logo.png   主标题标志（生成器导出）
  fonts/smcl-sans.ttf   中文子集（含 LICENSE.txt）
```

## 许可

- 代码：GPL-3.0-or-later（与上游 SMCL 一致），见 `LICENSE`。
- 主标题标志：几何与合成沿用 `nulla2011/bluearchive-logo`（MIT）。
- 中文字体子集：WenQuanYi Micro Hei（Apache-2.0 / GPLv3 + 字体嵌入例外），见 `assets/fonts/LICENSE.txt`。
- 本项目不包含 Minecraft 游戏文件，也不包含 Blue Archive 的任何原始美术素材。
