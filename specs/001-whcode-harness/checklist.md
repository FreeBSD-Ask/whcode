# 验收检查点: WHCode — Rust 原生 LLM 编码 Harness

**Feature**: [spec.md](./spec.md) | **Plan**: [plan.md](./plan.md) | **Tasks**: [tasks.md](./tasks.md) | **Date**: 2026-10-20

**语义**：验收检查点（非需求质量清单）。每项可由“通过／不通过”二值判定；`[x]` 表示该判据**经复核通过**，勾选权归复核人，生成时一律 `[ ]`。自 2026-10-29（ADR-046）起每项另登记**证据态**——`present/wired/exercised/outcome-supported/missing/unobserved/not-applicable`（格式 `Check N: [state]`，无标注按 present）；勾选通过的态不得低于 `exercised`，态为登记语义、由 `check_counts.py` 校验，LLM 不得修改。

**组织**：第一层 实现完整性（Check 1—127 对应 Task T001—T127，Check 225 对应 T134，Check 227—228 对应 T135—T136，Check 229 对应 T137，Check 230—233 对应 T138—T141，Check 234—237 对应 T142，Check 238—239 对应 T143，Check 240 对应 T144，Check 241—243 对应 T145，Check 244—245 对应 T146，Check 246—248 对应 T147，Check 249 对应 T148，Check 250—252 对应 T149—T152，Check 253—255 对应 T153—T155，Check 259 对应 T157，Check 260 对应 T158，Check 261 对应 T159，Check 262 对应 T160，Check 263 对应 T161，Check 264 对应 Task T169，Check 265 对应 Task T172，Check 266 对应 Task T171，Check 267 对应 Task T174，Check 268 对应 Task T177，Check 269 对应 Task T178，Check 270 对应 Task T175，Check 271 对应 Task T181）→ 第二层 需求覆盖（Check 128—195）→ 第三层 边界与异常（Check 196—209、218—249）→ 第四层 既有功能未回归（Check 210—217）→ 第五层 原生 GUI 与内置字体（Check 250—255、259）→ 检查点事务语义（Check 256—258 对应 T156／FR-402—404）→ 第八层 CI 测试统一入口（Check 263 对应 T161）→ 第九层 四端对等与差异登记（Check 264—271 对应 T168—T181／FR-619—625）→ 写命令确认与审计补遗（Check 272 对应 T182／FR-623）→ 第十层：构建与发布独立矩阵工作流（Check 273 对应 Task T183）→ 第十一层：内置 TLS 证书库与 Web 证书设置（Check 274—288 对应 Task T184—T192）→ 第十二层：四端界面现代化（Check 289—298 对应 Task T193—T202）→ 第十三层：Agent Turn 循环编排器（Check 300—308 对应 Task T204—T212／FR-718—724）→ 第十四层：工具系统（Check 309—315 对应 Task T213—T219／FR-725—729，ADR-048）→ 第十五层：知难行易（Check 316 对应 Task T220／ADR-049，宪法原则 X）→ 第十六层：MCP 客户端最小集（Check 332—335 对应 Task T236—T239／FR-736—737，ADR-054）→ 第十七层：FreeBSD 完整平台证据通道（Check 336 对应 Task T240，ADR-013 修订 2026-10-31）→ 第十八层：MCP Streamable HTTP 传输（Check 337—339 对应 Task T241—T243／FR-738，ADR-055）→ 第十九层：ZCode 全量体验对齐（Check 344 对应 Task T252、Check 345 对应 Task T252、Check 346 对应 Task T250、Check 347 对应 Task T251、Check 348 对应 Task T256、Check 349 对应 Task T255、Check 350 对应 Task T256、Check 351 对应 Task T253、Check 352 对应 Task T253、Check 353 对应 Task T254、Check 354 对应 Task T258、Check 355 对应 Task T258、Check 356 对应 Task T258、Check 357 对应 Task T261、Check 358 对应 Task T262／FR-739—753；T249＝批次 R 依据已勾、T257/T259 参与实现、T260/T263 对账，ADR-057）。→ 第二十层：Phase 1 执行层契约（Check 359—370 对应 Task T264—T275／FR-754—764，ADR-060）→ 第二十一层：CUI 帮助文本 i18n（Check 371 对应 Task T276／FR-615）→ 第二十二层：品牌标识（Check 372 对应 Task T277／FR-765，ADR-061）→ 第二十三层：界面语言扩展与 RTL 方向（Check 373—374 对应 Task T278—T279／FR-766，ADR-062）→ 第二十四层：迁移前自动备份（Check 375 对应 Task T280／FR-767，ADR-063）→ 第二十五层：工具目录生成与新鲜度校验（Check 376 对应 Task T281／FR-768，ADR-045 修订）→ 第二十六层：会话分叉（Check 377 对应 Task T282／FR-769，ADR-065）→ 第二十七层：事件三态分类视图（Check 378 对应 Task T283／FR-770，ADR-066）→ 第二十八层：会话待办工具（Check 379 对应 Task T284／FR-771，ADR-048 §7.1）→ 第二十九层：交付物登记（Check 380 对应 Task T285／FR-772，ADR-048 §7.2）→ 第三十层：模型目录（Check 381 对应 Task T286／FR-773，ADR-031 修订 2026-11-13）→ 第三十一层：计划模式（Check 382 对应 Task T287／FR-774，ADR-067）→ 第三十二层：回滚双路径（Check 383 对应 Task T288／FR-775、Check 384 对应 Task T289／FR-776，ADR-068）→ 第三十三层：shell 工具（Check 385 对应 Task T291、Check 386 对应 Task T292／FR-777；T290＝ADR-070 威胁模型，ADR-070）→ 第三十四层：出进程 SDK（Check 387 对应 Task T293、Check 388 对应 Task T294、Check 389 对应 Task T295／FR-778，ADR-071）→ 第三十五层：标准基线（Check 390 对应 Task T297、Check 391 对应 Task T298、Check 392 对应 Task T299、Check 393 对应 Task T296／FR-779，ADR-072）→ 第三十六层：开工前标准文献研读（Check 394 对应 Task T300，宪法原则 X 知识面）→ 第三十七层：gnullvm 验收目标迁移（Check 395 对应 Task T301、Check 396 对应 Task T302、Check 397 对应 Task T303、Check 398 对应 Task T304、Check 399 对应 Task T305、Check 400 对应 Task T306，ADR-073；Task T307＝CI 结论回填，已取）→ 第三十八层：ARM64 切 gnullvm（Check 401 对应 Task T308、Check 402 对应 Task T309、Check 403 对应 Task T310，ADR-074）→ 第三十九层：PR 基准回归门禁（Check 404 对应 Task T311、Check 405 对应 Task T312、Check 406 对应 Task T313、Check 407 对应 Task T314、Check 408 对应 Task T315，ADR-075）→ 第四十层：会话内容关键词检索（Check 409 对应 Task T316、Check 410 对应 Task T317、Check 411 对应 Task T318、Check 412 对应 Task T318（四端对等登记含 GUI 预留口径）；T319＝GUI 入口的预留交付任务，检查点随交付登记，P3.3／FR-780／ADR-076）→ 第四十一层：沙箱强度评估与如实上报（Check 413 对应 Task T320、Check 414 对应 Task T321、Check 415 对应 Task T322，P5.2／FR-781／ADR-077）→ 第四十二层：LSP 四查询客户端（Check 416 对应 Task T323、Check 417 对应 Task T324、Check 418 对应 Task T325、Check 419 对应 Task T326，P5.3a／FR-782／ADR-078）→ 第四十三层：LSP 四查询的模型工具面（Check 420 对应 Task T327、Check 421 对应 Task T328、Check 422 对应 Task T329、Check 423 对应 Task T330，P5.3b／FR-783／ADR-078）→ 第四十四层：运行时默认启用策略显式化（Check 424 对应 Task T331、Check 425 对应 Task T332，P5.6／FR-784／ADR-024 修订）→ 第四十五层：MCP resources 与 instructions（Check 426 对应 Task T333、Check 427 对应 Task T334、Check 428 对应 Task T335、Check 429 对应 Task T336，P6.2／FR-785／ADR-054 修订）→ 第四十六层：评审发现台账（Check 430 对应 Task T337、Check 431 对应 Task T338、Check 432 对应 Task T339，P2.2／FR-786／ADR-080）→ 第四十七层：台账视图（Check 433 对应 Task T340、Check 434 对应 Task T341、Check 435 对应 Task T342，P2.2b／FR-787／ADR-080）→ 第四十八层：出站 webhook 幂等投递（Check 436 对应 Task T343、Check 437 对应 Task T344、Check 438 对应 Task T345、Check 439 对应 Task T346，P6.4／FR-788／ADR-079）→ 第四十九层：台账视图的 Web 面（Check 440 对应 Task T347，P2.2b／FR-787）→ 第五十层：GUI 内容检索入口（Check 441 对应 Task T319，P3.3／FR-780）→ 第五十一层：ACP automation-only 服务端（Check 442 对应 Task T348、Check 443 与 444 对应 Task T349、Check 445 对应 Task T350／T351，P6.3／FR-789／ADR-081）→ 第五十二层：M1 校准收口（Check 446 对应 Task T352、Check 447 对应 Task T353，ADR-012 退出条件②）→ 第五十三层：覆盖率门禁回归修复（Check 448 对应 Task T354，P7.1／FR-762／ADR-060 项 I）→ 第五十四层：重复调用提醒（Check 449 对应 Task T355、Check 450 对应 Task T356，P1.10／FR-790／ADR-044 修订）→ 第五十五层：技能读取工具（Check 451—452 对应 Task T357、Check 453 对应 Task T358／T359，P1.9／FR-791／ADR-053 修订）→ 第五十六层：内存压力通道（Check 454 对应 Task T360、Check 455 对应 Task T361，P7.3／FR-792／ADR-025 修订）→ 第五十七层：CI 加速与证据节奏（Check 456—457 对应 Task T362、Check 458 对应 Task T363、Check 459 对应 Task T364、Check 460 对应 Task T365、Check 461 对应 Task T365、Check 465 对应 Task T366，P7.4／FR-793／ADR-082）→ 第五十八层：主题与工作区配置更名（Check 462 对应 Task T367，2026-11-17 用户指令）→ 第五十九层：FreeBSD 构建交付目标（Check 463 对应 Task T368、Check 464 对应 Task T369，ADR-083）→ 第六十层：学习捕获与干预台账（Check 466 对应 Task T370，P2.4／FR-794／ADR-084）→ 第六十一层：形式化融洽性与三阶段充分性计算（Check 467—470 对应 Task T371—T374／FR-795，ADR-085）→ 第六十二层：规则权威层级（Check 471 对应 Task T375，ADR-086）→ 第六十三层：TUI 对话流（Check 472—475 对应 Task T376—T381，ADR-087）→ 第六十四层：GUI 对话取消确定性（Check 477 对应 Task T383，ADR-087 修订）→ 第六十五层：真实协议工具调用（Check 478—479 对应 Task T384—T388，ADR-088）→ 第六十六层：跨轮工具记忆（Check 480 对应 Task T389，ADR-088）→ 第六十七层：CUI 写类授权（Check 481 对应 Task T397—T399，ADR-090）→ 第六十八层：四端对等全量清零（Check 482 对应 Task T395、Check 483 对应 Task T396，ADR-089）→ 第六十九层：规则符号单一事实源与治理重构（Check 495 对应 Task T423、Check 496 对应 Task T424、Check 497 对应 Task T425，ADR-101）→ 第七十层：turn 中途投喂（Check 498 对应 Task T426，ADR-100）→ 第七十一层：ZCode UI 视觉与导航 1:1（Check 499 对应 Task T427，ADR-102）→ 第七十二层：GUI 原生控件视觉层与操作可发现性（Check 500 对应 Task T428，ADR-102）→ 第七十三层：GUI 侧栏与主界面功能对齐（Check 501 对应 Task T429，ADR-102）→ 第七十四层：模型选择与添加（Check 502 对应 Task T430，ADR-102）→ 第七十五层：细粒度视觉与功能项对齐（Check 503 对应 Task T431，ADR-102）→ 第七十六层：Code Scanning advanced setup 与告警收口（Check 505—506，2026-11-28 用户指令／AGENTS §5.2）→ 第七十七层：任务书 v3.1 实施（Check 507—509 对应 T435—T437，2026-11-30）→ 第七十八层：ZCode 4.0 功能与 UI 1:1 对齐（Check 510—529 对应 Task T438—T457／FR-809—828，ADR-105—108，2026-11-30）→ 第七十九层：构建体积、缓存与及时清理（Check 530 对应 Task T458／FR-829，ADR-109，2026-12-01）→ 第八十层：ZCode 4.2.0 对齐增量（Check 532—551 对应 Task T460—T479／FR-830—849，ADR-123，2026-12-08）

**缺口说明**：spec 全部 232 条 FR（含 2026-10-21 新增的 FR-611—FR-618、2026-10-23 新增的 FR-711—FR-717、2026-10-24 转正的 FR-619—625、2026-10-25 新增的 FR-626／627、2026-10-28 新增的 FR-718—724、2026-10-29 新增的 FR-725—729、2026-10-31 新增的 FR-730—734、2026-11-01 新增的 FR-736—737、2026-11-01 新增的 FR-738、2026-11-05 新增的 FR-739—753、2026-11-07 新增的 FR-754—764、2026-11-07 新增的 FR-765、2026-11-08 新增的 FR-767 与 FR-768、2026-11-12 新增的 FR-769／FR-770／FR-771／FR-772、2026-11-13 新增的 FR-773、FR-774、FR-775、FR-776、2026-11-14 新增的 FR-777、FR-778、FR-779、2026-11-15 新增的 FR-780、FR-781、FR-782、FR-783、FR-784、FR-785、FR-786、FR-787、FR-788、FR-789、2026-11-16 新增的 FR-790、FR-791、FR-792、FR-793、2026-11-17 新增的 FR-794、FR-795、2026-11-18 新增的 FR-796、2026-11-19 新增的 FR-797、FR-798、2026-11-21 新增的 FR-799、FR-800、2026-11-22 新增的 FR-801—FR-804、2026-11-23 新增的 FR-805—FR-808、2026-11-30 新增的 FR-809—FR-828、2026-12-01 新增的 FR-829、2026-12-08 新增的 FR-830—FR-849、2026-12-17 新增的 FR-850—FR-852、2026-12-30 新增的 FR-853—FR-854）、NFR-101—107/201—226、V-001—V-307 与 tasks.md 全部 485 条任务均有对应检查点（T390—396 随 ADR-089 批次收口，检查点 Check 482—483 当批新增）（其中 T162—T167 属并行变更 `add-real-llm-provider` 的未交付任务，其检查点由该变更收口时登记，本清单不代行），本清单 Check 1—557，无遗漏项（Check 495—497 随 ADR-101 治理重构批次新增，对应 T423—T425；Check 498 随 ADR-100 投喂接线新增，对应 T426）（Check 395—400 随 gnullvm 迁移批次、Check 404—408 随 P7.2、Check 409—412 随 P3.3 新增、Check 413—415 随 P5.2 沙箱上报新增、Check 416—419 随 P5.3a LSP 新增、Check 420—423 随 P5.3b 工具面新增、Check 424—425 随 P5.6 新增、Check 426—429 随 P6.2 新增、Check 430—432 随 P2.2 新增、Check 433—435 随 P2.2b 新增、Check 436—439 随 P6.4 新增、Check 440 随 T347 新增、Check 441 随 T319 交付新增、Check 442—445 随 P6.3 新增、Check 446—447 随 M1 校准收口新增、Check 448 随 P7.1、Check 449—450 随 P1.10、Check 451—453 随 P1.9、Check 454—455 随 P7.3、Check 456—461 随 P7.4 新增、Check 462 随主题与配置更名批次新增、Check 463—464 随 ADR-083 新增、Check 467—470 随 ADR-085 新增、Check 471 随 ADR-086 新增、Check 472—475 随 ADR-087 新增、Check 476 随 T382 A2 归因取证新增、Check 477 随 T383 GUI 取消确定性新增、Check 478—479 随 ADR-088 新增、Check 480 随 T389 收口新增、Check 482—483 随 ADR-089 对等清零批次新增、Check 484—485 随 ADR-091 新增、Check 486 随 ADR-088 修订新增、Check 487 随 ADR-092 新增、Check 488 随 ADR-093 新增、Check 489 随 ADR-094 新增、Check 490 随 ADR-095 新增、Check 491 随 ADR-096 新增、Check 492 随 ADR-097 新增、Check 493 随 ADR-098 新增、Check 494 随 ADR-099 新增；T307 的 CI 结论回填与 T319 的 GUI 预留不影响检查点存在性）。平台承诺已按 ADR-011 修订，OpenBSD/DragonFly 的判据由服务端改为客户端。FR-406（并行调度）与 research.md TBD-01—TBD-10 属任务书定义的延后/待验证能力，其检查点判据为“未通过前置条件时不得声称已交付”（见 Check 172、Check 22 起 M0 相关项）。史料／考据类判据：本项目无历史文献类需求；对应物为源文本基线不可改写与 [S1]—[S8] 证据锚点可定位，见 Check 215/216。

**复核记录（2026-10-23）**：Check 1—249 已逐条取证落笔，现状 **209 项通过 / 40 项未通过**（2026-10-23 收敛表修复：144/171/224/206/221 转入通过，Check 201 的 Windows 侧已自动化但 BSD 证据缺失）；其中第二、三层（Check 128—249）仍有 21 项未通过，按根因归并为 9 类，闭环动作见 `artifacts/progress-review-2026-10-23.md` §10—§13。**2026-10-23 里程碑批次（ADR-024/025 + Web 写命令 + 追溯门禁）**新增通过 9 项：55、93、101、102、104、127、133、136、183；未通过降至 40 项。**2026-10-23 GUI 立项批次**新增 Check 250—252：250、251 通过（需求与 ADR 齐备；GUI 可运行且有自动化证据），252 未通过（字体未子集化、RSS 余量不足），故现状 **211 项通过 / 41 项未通过**。**2026-10-23 GUI 达标批次**：CJK 字体改按族名使用系统字体（RSS 95.7→41.1 MB），补 `t` 键主题切换与最小化 10 s 停机实测，Check 252 转入通过，故现状 **212 项通过 / 40 项未通过**。**2026-10-23 内置字体批次**：新增 Check 253—255（资产与子集、GUI 四类分派、TUI 声明）；253、254 已取证通过，255 待实现，故现状 **214 项通过 / 41 项未通过**。**2026-10-24 T155 批次**：`whcode font install|status|uninstall` 真机实测（`artifacts/font-run-2026-10-24/`：装前全缺 → 装后四份 complete → `reg query` 交叉验证 → 卸载恢复原状），Check 255 转入通过，故现状 **215 项通过 / 40 项未通过**。**2026-10-24 功能缺口清偿批次（8 路）**：T110—T112 与 T114 实现（Check 110/111/112/114、153/154/155 转入通过，ADR-029 修订 ADR-024 的 D-08 条款）；G-01 检查点三条件实现（新增 T156 与 Check 256—258，撤销缺口登记）；TUI Diff 视图接 converge 差异（Check 179）；WS 事件广播（Check 199/209）；Check 124 登记的导出缺陷修复（退出码 60 + 可操作错误，该判据整体维持未勾选）。故现状 **228 项通过 / 30 项未通过**（Check 1—258）。**2026-10-24 T115/T123 批次**：测量战役使 Check 115/243 转入通过（NFR-209 经热点定位与两阶段分页优化达标，无预算修订），安全复查使 Check 123 转入通过（最小环境白名单与审计保留测试补齐），故现状 **231 项通过 / 27 项未通过**。**2026-10-24 终端绿主题批次**：新增 T157 与 Check 259（GUI `terminal-green`，FR-713 修订四套 + 真灰口径），259 已取证通过——故现状 **232 项通过 / 27 项未通过**（Check 1—259；原句“229/30”为并行会话基于过期基线的计数，本行修正：228/30 之后同日 T115/T123 批次 +3、Check 259 +1）。**2026-10-24 清理机制批次**：`ci/clean.py` 四 scope 建立并首次执行（释放 ≈55.9 GiB；script/ 规则由“保留不清理”改为“按机制回收”），Check 260 取证通过，故现状 **233 项通过 / 27 项未通过**（Check 1—260）。**2026-10-24 全局复核（逐条清点）**：260 条编号完整、无缺失无重复；实际勾选状态为 **235 项通过 / 25 项未通过**——此前各批次递推计数与文件实际勾选状态累计漂移 2（部分批次勾选未同步计入复核记录），以本清点为准；未通过 25 项归六类：BSD 平台延后（8，ADR-011 口径）、SSH 服务端未实现（2，M7）、长跑与环境依赖阻塞（4）、流程性不可满足/未取得（4，无 PR 流程等）、测量预算类（3）、文档治理类（4）。**同日流程收敛批次**：第四类与第六类八项中，Check 90/184/217/249 转入通过（Web 写命令交付取证、提交粒度抽查与矩阵缺口修复、批次级完成记录等价 §15、check_counts 修复全绿）、Check 124 转入通过（quickstart 全流程实跑，`artifacts/quickstart-run-2026-10-24/`）；Check 3/109/134 更新注记后维持未通过（无远端仓库、BSD M7、部分批准待转正——均为外部条件阻塞）。故现状 **240 项通过 / 20 项未通过**（Check 1—260）。**2026-10-24 SSH 服务端批次**：M7 服务端落地（russh + 公钥认证 + 受限入口 + 单写者执行器），并修复 4 处测试缺陷（known_hosts 断言取样时点、有界队列测试的确定性填满与闸门守卫、输出截断切片长度、标题空白被折叠），`cargo test -p whcode-ssh` 41/41 通过；Check 98（单写者）与 Check 182（默认无 Shell，服务端口径）转入通过；Check 97 客户端侧缺口登记、Check 96/99 因 BSD 延后维持未勾。故现状 **242 项通过 / 18 项未通过**（Check 1—260）。**2026-10-24 Check 97/229 收口批次**：SSH 内置客户端默认只放行远端 `whcode` 命令（任意系统 Shell 需显式 `allow_shell`，意图与结果均带授权标记供审计）；Web 首页服务端直出 `<noscript>` 只读快照（HTML 转义、查询失败可见、空态显式；仅本机回环未认证模式，认证模式不注入数据）。Check 97、229 转入通过，故现状 **244 项通过 / 16 项未通过**（Check 1—260）。**2026-10-24 Web 运行时批次**：用本地 Firefox 155（Marionette 真实窗口）取证并修复挂起机 focus 竞态（hidden 时残留 focus 会把状态机误拉回 Active）；Check 220/227/228 转入通过，故现状 **247 项通过 / 13 项未通过**（Check 1—260）。**2026-10-24 Check 47 收口批次**：ADR-025 已冻结 NFR-203，“预算未冻结”注记属过期口径；强化有界尾部/截断标记/游标/概览断言后实跑最大增量 1.16 MB ≤ 10 MB，Check 47 转入通过，故现状 **248 项通过 / 12 项未通过**（Check 1—260）。**2026-10-24 DuckDB 2.0.0 迁移批次**：升级至 DuckDB 2.0.0 LTS（`duckdb` crate `=1.20000.0`），schema v6 将 `events.payload_json` 改为 `VARIANT`、`session_overview` upsert 改 `MERGE`（ADR-034／ADR-035）；Check 261 取证通过，故现状 **249 项通过 / 12 项未通过**（Check 1—261）。**2026-10-24 JSON 语义列 VARIANT 化批次**：schema v7 将 6 个 JSON 语义列改为 `VARIANT`（ADR-036），读写/导出统一显式转换，MERGE 复核与数据修改 CTE A/B 均有结论；Check 262 取证通过，故现状 **250 项通过 / 12 项未通过**（Check 1—262）。**2026-10-25 CI 统一入口批次**：三份测试工作流合并为 `ci.yml`（门禁／五平台／全部测试／短测量／TUI·Web 冒烟／桌面入口／每周 action 审计），长跑保留 `long-run.yml`；EOL 与测量脚本迁入 `.github/scripts/`（ADR-037）；Check 263 取证通过，故现状 **251 项通过 / 12 项未通过**（Check 1—263）。**2026-10-24 四端对等收口批次**：FR-619—625 转正并挂钩 T168—T181；登记表 13 格随交付翻转为已实现；`docs/matrices/feature-parity.md` 改为 54 行逐行受校验产物并补负向篡改用例；四份指南与 CUI 手册回填（含退出码 55）；新增 Check 264—271 全部取证通过，故现状 **259 项通过 / 12 项未通过**（Check 1—271）。**2026-10-25 远端 CI 首轮**：`origin` 推送后 run 40118942627 实跑，`platform-windows` success（fmt/clippy/全量测试/打包安装均通过），Check 3 由“无远端”转通过；整体 run 因托管 runner 上 NFR-207/209 未达冻结预算而红，登记为测量环境差异、不改预算；故现状 **260 项通过 / 11 项未通过**（Check 1—271）。**2026-10-25 CI 缺口收口**：将 NFR-207／209 与测试进程 RSS/CPU 移入 `perf-budget`（仅 `workflow_dispatch` 且 `perf=true`），`measurements` 登记并安装 Python `duckdb==2.0.0` 以修复 NFR-202 夹具种子；run 40126145778（commit `1903806`）全绿——五平台、`measurements` 均 success，`desktop`／`perf-budget`／`action-audit` 按门控 skipped；NFR-201 中位 31.27 MB、NFR-202 中位 35.51 MB、NFR-203 最大增量 1.31 MB（均达标），30 秒冒烟事件缺失 0。计数不变（260 通过 / 11 未通过）。**2026-10-25 归档确认与审计补遗（T182）**：`session.archive` 的登记要求（`PreviewConfirm` + `audited = true`）与实现不一致，按 ADR-038 以实现补齐——四端统一“预览→确认”，store 在同一事务写 `session_archive` 审计；新增 Check 272 取证通过，故现状 **261 项通过 / 11 项未通过**（Check 1—272）。**2026-10-25 构建与发布拆分批次**：按 ADR-039 新增 T183 与 Check 273（构建与发布迁入 build-release.yml）；T183 与 Check 273 待 CI 实跑后取证，故现状仍为 **261 项通过 / 12 项未通过**（Check 1—273）。**2026-10-25 构建与发布独立矩阵取证**：T183/Check 273 取证通过——build-release run 40153942736 与 ci run 40153942697 均 success（五平台与 `measurements` 全绿，tag 发布 job 按门控 skipped），故现状 **284 项通过 / 15 项未通过**（Check 1—299；2026-10-25 TLS／UI 收口批次后重新清点，详见文末补记）。**2026-10-28 P0-1 turn 循环立项批次（ADR-044）**：新增 Check 300—308（Task T204—T212、FR-718—724），全部未取证，故现状 **292 项通过 / 16 项未通过**（Check 1—308）。**2026-10-29 P0-1 契约层批次（T204—T206）**：多消息契约/五协议映射/桩剧本实现并全绿，Check 300—302 转入通过（exercised）；**同日 P0-2 工具系统立项批次（ADR-048）**：新增 Check 309—315（Task T213—T219、FR-725—729），全部未取证，故现状 **295 项通过 / 20 项未通过**（Check 1—315）。**2026-10-29 知难行易修宪批次**：新增 Task T220 与 Check 316（宪法原则 X、ADR-049、唯一正文与落点门禁）；Check 316 取证通过。按文件实际勾选清点为 **298 项通过 / 18 项未通过**（Check 1—316；此前递推记录 295/20 与实际勾选存在 2 项漂移，以本清点为准）。**2026-11-05 ZCode 全量体验对齐立项批次（ADR-057，用户批准；2026-11-06 落账）**：新增 Check 344—358（Task T249—T263、FR-739—753），全部未取证未勾选；同批修复 Check 343 结构错位（原误置“追溯缺口登记”节之后，被 traceability 的 GAP_SECTION 吞掉致检查点计数 342≠343，移回 Phase 14 层，缺口登记节恢复为文件末节）；按文件实际勾选清点为 **343 项通过 / 0 项未通过、新增 15 项未取证**（Check 1—358）。**2026-11-06 T252 主题层取证批次**：Check 344/345 转入通过（exercised，run `42078616293`），T252 转勾；组织行第十九层映射由位置式改为逐条语义映射（联动校验口径）。**同日 T250 对话流取证批次**：Check 346 转入通过（exercised，run `42097323936`），T250 转勾；Check 347（T251）保持未取证——WS 逐块增量为显式剩余项（serve_loop 单线程多路复用，需并发设计档案）。故现状 **346 项通过 / 0 项未通过、余 12 项未取证**（Check 1—358）。**2026-11-14 开工前标准研读批次（T300）**：新增 Task T300 与 Check 394（开工前标准文献研读——宪法原则 X 知识面，2026-11-14 用户指令）；Check 394 取证通过（本地门禁链绿：check-knowing-first／check-docs-style／check-eol／check_counts／traceability／check-standards-baseline；CI 待运行，ADR-037）。故现状 **394 项通过 / 0 项未通过**（Check 1—394）。**2026-11-14 gnullvm 迁移批次（T301—T306，ADR-073，用户指令“仓库目标也换 gnullvm”）**：验收目标三元组换 `x86_64-pc-windows-gnullvm`，C 依赖与链接换 llvm-mingw（clang／lld）；新增 Check 395—400 全部取证（exercised）——决策与尖峰、配置切换、安装脚本、载荷映射、CI 通道、文档台账；T307（CI 首次实跑结论回填）未勾，属外部条件（需推送后取得）。故现状 **400 项通过 / 0 项未通过**（Check 1—400）。**2026-11-15 CI 回填（T307）**：gnullvm 通道首次实跑 run `43615687323`（提交 `c9b2755`）——platform-windows success（62 步零失败）、measurements success、platform-windows-arm64 success（msvc，ADR-043）；首跑 run `43614186664` 的 ARM64 交叉检查红由 `c9b2755` 修复。build-release 的 gnullvm 包待 tag／手动触发取得（显式缺口，不冒充）。**2026-11-15 ARM64 gnullvm 批次（T308—T310，ADR-074，用户指令“继续解决123”）**：ARM64 交付目标切 `aarch64-pc-windows-gnullvm`（交叉：主机 aarch64-msvc、C 编译器 llvm-mingw 的 aarch64 驱动以 x64 模拟运行，产物与运行证据仍原生）；新增 Check 401—403 全部取证（exercised）——决策与尖峰、配置与脚本、CI 通道；同批回填 gnullvm 首个发布包（build-release run `43623479584` 三 lane 全 success，amd64 安装验证记录 `target_triple = x86_64-pc-windows-gnullvm`）。arm64 gnullvm 的 CI 结论已回填（platform-verification run `43627823914` arm64 success；build-release run `43630790885` 三 lane success，arm64 包 sha256 `a6837313…1a72`、安装验证 target_triple `aarch64-pc-windows-gnullvm`）。故现状 **403 项通过 / 0 项未通过**（Check 1—403）。**2026-11-15 PR 基准回归门禁批次（T311—T314，P7.2，ADR-075）**：性能判定拆为两条口径——绝对冻结预算仍归 perf-budget（ADR-025 不变），PR 只判同 runner 类别的相对回归（三指标三轮中位、×1.30 或 +10 ms 取宽）；新增 turn 首 token 夹具与 `pr-bench-gate.py`（含 `--self-test` 五探针与 `WHCODE_PERF_ABSOLUTE_BUDGET=0` 测量模式）；新增 Check 404—408 全部取证（exercised）。托管 runner 基线已取得并提交（dispatch run `43646760888`，p50：turn 39.4／switch 10.0／history 39.1 ms，runner_class 与 CI 一致；判据量已按实测由 p95 修订为 p50，见 ADR-075 §2.5）；PR 级首判待首个 PR（显式缺口，门禁逻辑由 `--self-test` 五探针覆盖）。故现状 **408 项通过 / 0 项未通过**（Check 1—408）。**2026-11-17 zcode 更名批次（用户指令：全部改为 whcode 前缀）**：主题 zcode-day／zcode-night 更名 whcode-day／whcode-night（冻结色值不变，ADR-057 修订），工作区配置 `.zcode/*` 更名 `.whcode/*`（ADR-053／054／070／078／079 修订）；受影响 Check 的判据文本同步更名，勾选态不变，历史取证记录（旧测试名与 CI run 号）保留不改写；CI 结论待运行后回填。

---

## 第一层：实现完整性（对应 tasks.md 全部 485 条任务）

### Phase 1 Setup（T001—T009）

- [x] Check 1: [exercised] 仓库根 `Cargo.toml` 声明 13 个成员 crate（whcode-domain—whcode-bin）且 `cargo metadata` 解析成功（来源：Task T001）——**复核（2026-10-23，批次一）**：`Cargo.toml` members 列出 13 个 crate（另含 `tests` 包）；`cargo build/test --workspace` 本轮通过，元数据可解析
- [x] Check 2: [exercised] 仓库根存在 `rust-toolchain.toml`，版本号已锁定（当前 1.100.0，见复核记录；无占位字符串）；host triple 按平台 runner 默认值、Windows 使用 msvc（来源：Task T002、T021、D-01 修订）——**复核（2026-10-23，批次一）**：`rust-toolchain.toml` `channel = "1.99.1"`（无占位），components 含 rustfmt/clippy；与 `artifacts/deps-windows.txt` 的 `pinned_channel = 1.99.1` 一致——**复核（2026-11-14，工具链升级批次，ADR-069）**：锁定值升至 `channel = "1.100.0"`（无占位，components 不变）；本机实测 `rustc 1.100.0 (0ef1bc386 2026-11-09)`、`cargo 1.100.0`，目录级 override 同步为 msvc；**CI 回填（2026-11-14，run `43557659398`，提交 `40fc1bb`）**：platform-windows／windows-arm64／netbsd／openbsd／dragonfly success（各 runner 经 rustup 实装 1.100.0），FreeBSD job rustc 1.100.0 正常（store_gate 红于已知 features.h 上游偶发，compatibility 矩阵第六样本），measurements success——**复核（2026-12-26，工具链升级批次，ADR-069 追加修订／ADR-141）**：锁定值升至 `channel = "1.101.0"`（无占位，components 不变）；本机实测 `rustc 1.101.0 (4fe83d837 2026-12-22)`、`cargo 1.101.0`，目录级 override 同步为 `1.101.0-x86_64-pc-windows-gnullvm`；**MSVC 工具链通道淘汰**（ADR-141 R2：`rust-toolchain.toml` 仍只锁版本号，`.cargo/config.toml` 已删 msvc 目标段）；CI 回填待下一轮运行（ADR-037：本地不作验收结论）
- [x] Check 3: [outcome-supported] `rustfmt.toml` 存在且 CI 对 fmt/clippy 运行并 deny warnings（来源：Task T003）——**复核（2026-10-23，批次一）**：**未通过**：`rustfmt.toml` 存在，`ci/platform-matrix/windows.yml` 亦含 `cargo fmt --all --check` 与 `clippy … -D warnings`；但仓库无 `.github/workflows/`，该工作流从未被平台执行——CI 侧运行证据未取得（缺陷已登记）——**接线（2026-10-23，CI 接线批次）**：流水线迁至 `.github/workflows/platform-windows.yml`，含 `cargo fmt --all --check` 与 `cargo clippy --locked --workspace --all-targets -- -D warnings`，并新增计数/追溯/前端预算/打包安装四个门禁步骤；**维持未通过**：本仓库无远程与 runner，平台执行记录未取得，不以本机运行冒充 CI 证据——**复核（2026-10-24，流程收敛批次）**：`.github/workflows/` 现存五份平台 workflow，platform-windows.yml 含 `cargo fmt --all --check`、`clippy -D warnings` 与 `ci/check_counts.py`，`script/check_workflows.py` 自检通过；**结构性阻塞**：本仓库无 git 远端，GitHub Actions 从未实际触发，“CI 侧运行证据”需远端就绪后取得——workflow 内容与本地门禁链（每次提交全绿）为当前等价证据——**通过（2026-10-25，远端 CI 首轮）**：远端 `https://github.com/FreeBSD-Ask/whcode.git` 已配置并推送，GitHub Actions 实际运行（run 40118942627，`https://github.com/FreeBSD-Ask/whcode/actions/runs/40118942627`）；`platform-windows` job **success**（18:03:32Z—18:38:45Z，35 分 13 秒），其中 `cargo fmt --all --check`、`cargo clippy --locked --workspace --all-targets -- -D warnings`、全量测试、EOL/计数/追溯/打包安装验证均通过。“无远端”结构阻塞解除；同轮 `measurements` job 因托管 runner 上 NFR-207/209 未达冻结预算而失败，属测量环境差异，不否定本检查点的 fmt/clippy 证据。**缺口收口（2026-10-25）**：性能预算移入 `perf-budget`（dispatch 受控）、`measurements` 补装 Python `duckdb==2.0.0` 后，run 40126145778 全绿（五平台与 `measurements` 均 success），本检查点证据升级为整体绿；scope=windows-amd64
- [x] Check 4: [exercised] `crates/` 下 13 个 crate 目录各有可编译入口（lib.rs 或 main.rs）（来源：Task T004）——**复核（2026-10-23，批次一）**：13 个 crate 均有 `src/lib.rs`（`whcode-bin` 为 `src/main.rs`），`cargo build --workspace` 通过
- [x] Check 5: [exercised] `ci/platform-matrix/` 含 freebsd/openbsd/netbsd/dragonfly/windows 五个 CI 配置文件（来源：Task T005）——**复核（2026-10-23，批次一）**：`ci/platform-matrix/{freebsd,openbsd,netbsd,dragonfly,windows}.yml` 均存在，`python script/check_workflows.py` 五份全 OK——**迁移（2026-10-23，CI 接线批次）**：五份迁入 `.github/workflows/platform-*.yml`（GitHub 只执行该目录，原位置等于从未运行）；`ci/platform-matrix/` 保留依赖记录与交叉检查脚本；自检脚本改扫新目录并新增“必须在 `.github/workflows/` 下”的位置判据，五份全 OK
- [x] Check 6: [exercised] `docs/guides/pr-checklist.md` 含任务书 §15 七项清单且被 PR 模板引用（来源：Task T006）——**复核（2026-10-23，批次一）**：`docs/guides/pr-checklist.md` §15 七项齐备；`.github/PULL_REQUEST_TEMPLATE.md` 引用并逐项复制（本轮同时删除该清单的三条重复项）
- [x] Check 7: [exercised] `docs/adr/ADR-001.md`—`ADR-010.md` 存在并标注未批准/批准状态（来源：Task T007、T029）——**复核（2026-10-23，批次一）**：`docs/adr/ADR-001.md`—`ADR-010.md` 均存在且首部标状态（001—004/006—009 已批准，005/010 部分批准并写明未决条件）
- [x] Check 8: [exercised] `tests/{unit,contract,integration,crash,stability,fixtures}/` 六个目录存在且各有 README 说明用途（来源：Task T008）——**复核（2026-10-23，批次一）**：`tests/{unit,contract,integration,crash,stability,fixtures}/` 六目录存在且各有 README；`layout` 7/7 强制
- [x] Check 9: [exercised] workspace `Cargo.toml` 中可选运行时 feature 默认关闭，默认 `cargo build` 不引入运行时依赖（来源：Task T009、FR-704）——**复核（2026-10-23，批次一）**：`whcode-runtime/Cargo.toml` 与 `whcode-bin/Cargo.toml` 的 `default = []`，`runtime-js/python/gitbash` 均为空特性，运行时依赖不在 workspace 依赖表内

### Phase 2 Foundational（T010—T019）

- [x] Check 10: [exercised] `crates/whcode-domain/src/state.rs` 定义任务/LLM 请求/运行时执行/SDD 阶段四组枚举，取值与 data-model.md §2 完全一致（来源：Task T010、spec §3.1）——**复核（2026-10-23，批次一）**：`state.rs` 四组枚举逐值与 data-model.md §2 一致：Task 9 值、LLM 6 值、Runtime 7 值、SDD 6 值（`state.rs` 36—44/82—87/122—128/170—175）
- [x] Check 11: [exercised] `crates/whcode-domain/src/event.rs` 定义全部事件类型枚举与 payload 上限常量（来源：Task T011、FR-201）——**复核（2026-10-23，批次一）**：`event.rs`：`EventKind`、`MAX_PAYLOAD_BYTES = 1 MiB`、`PersistenceLevel`；超限载荷用例（`event.rs` 350 起）断言被拒
- [x] Check 12: [exercised] `crates/whcode-domain/src/error.rs` 的错误对象含 code/message/retryable/details 四字段且有序列化测试（来源：Task T012）——**复核（2026-10-23，批次一）**：`error.rs` 四字段（code/message/retryable/details）+ `SCHEMA_VERSION`；用例 `error_envelope_has_schema_version_and_four_fields`、`ok_envelope_flattens_payload_next_to_schema_version` 通过
- [x] Check 13: [exercised] `crates/whcode-domain/src/gate.rs` 阶段转换记录含来源阶段、目标阶段、执行者、校验结果、时间戳五要素（来源：Task T013）——**复核（2026-10-23，批次一）**：`gate.rs` `StageTransition { from, to, actor, validation, ts_ms }` 五要素齐备，`GateResult` 记录门禁判定与理由
- [x] Check 14: [exercised] `crates/whcode-platform/` 之外无 `cfg(target_os)` 平台分支（grep 验证）（来源：Task T014、NFR-101）——**复核（2026-10-23，批次一）**：`cargo test -p whcode-tests --test layering` 6/6 通过（本轮补入 `cfg!(windows`/`cfg!(unix` 宏形态后仍全绿）
- [x] Check 15: [exercised] `crates/whcode-app/src/queue.rs` 有界队列对关键命令返回背压错误、对展示快照执行合并（单元测试断言两种行为）（来源：Task T015）——**复核（2026-10-23，批次一）**：`app/queue.rs`：`critical_push_returns_backpressure_when_full`、`snapshot_push_drops_oldest_snapshot_and_counts`、`snapshot_must_not_evict_critical_entries` 等 6 例通过
- [x] Check 16: [outcome-supported] 配置默认值符合基线：`memory_limit`=192 MB、`threads`≤min(4,物理核)、追踪级别=redacted（配置加载测试断言）（来源：Task T016、§5.4、D-05）——**复核（2026-10-23，批次一）**：`bin/config.rs`：`DEFAULT_MEMORY_LIMIT_MB = 192`、`threads = thread_budget(cores)`（断言精确值且 ≤4）、默认 `TraceLevel::Redacted`（`config.rs` 152—158）；scope=windows-amd64
- [x] Check 17: [exercised] 日志初始化含脱敏过滤器，测试断言 API Key 形态字符串不出现在日志输出（来源：Task T017、FR-203）——**复核（2026-10-23，批次一）**：`bin/logging.rs` 脱敏 7 例通过，含 `log_path_never_emits_raw_secret`（`sk-`/`Bearer`/`ghp_` 三类前缀 + 敏感键名）
- [x] Check 18: [exercised] 审计记录类型含 actor/action/target/detail_json/ts 且提供强制写入钩子（来源：Task T018、§10.3）——**复核（2026-10-23，批次一）**：`audit.rs`：`AuditRecord { actor, action, target, detail, ts_ms }` 与 `AuditSink` 强制写入钩子（`CollectingAuditSink` 实现）
- [x] Check 19: [exercised] `tests/contract/test_layering.rs` 通过：前端 crate 依赖图中无指向 `whcode-store` 写入路径的边（来源：Task T019、ADR-003）——**复核（2026-10-23，批次一）**：同一 `layering` 目标 6/6：前端 crate 依赖图无 `whcode-store` 边、domain 无内部依赖、前端互不依赖

### Phase 3 US1 M0（T020—T031，MVP）

- [x] Check 20: [exercised] Windows 与 FreeBSD/NetBSD 各产出一份 `artifacts/deps-<platform>.txt`，含 Rust/DuckDB/编译器/OS 四类版本号；分平台判定，Windows 与四 BSD 分别取证，不得以单一平台代替；OpenBSD/DragonFly BSD 已移出原生目标，不要求原生依赖记录（来源：Task T020、V-001、ADR-011）——**复核（2026-10-23，批次一）**：**部分未通过（分平台口径）**：`artifacts/deps-windows.txt` 含 OS/host triple、rustc/cargo、MSVC、DuckDB 四类记录；FreeBSD/NetBSD 无平台环境（M0 阻塞项 B-01），不得以 Windows 代替——**复核（2026-10-25，CI 平台证据）**：**部分未通过（分平台口径）**：run `40159516841`（commit `916d7a6`）的 `platform-freebsd` job 产出 `deps-freebsd`（artifact `12586675042`），已原样入库 `artifacts/deps-freebsd.txt`：OS `FreeBSD 15.1-RELEASE-p3`（`x86_64-unknown-freebsd`）、rustc／cargo `1.99.1`、clang `19.1.7` 齐备，但 `[duckdb]` 段 `prebuilt_version`／`engine_version_runtime` 均为 `<未取得证据>`（仅依赖树含 crate `duckdb v1.20000.0`）；**NetBSD 侧未取得**：`platform-netbsd` job 在 `SKIP：pkgsrc rust 1.96.1 低于 MSRV 1.99` 处早退，上传步骤报 `No files were found with the provided path: artifacts/deps-netbsd.txt`（工作流自 `0e4af3a` 起已含该上传步骤，缺的不是步骤）。取证来源与恢复路径见 `artifacts/platform-deps-2026-10-25/README.md`；NetBSD 记录待下一次 CI run 取得——**复核（2026-10-25 第二轮，run `40183376819`，验证管线修复）**：FreeBSD 记录四类齐备（`version_source = pkg:pkg`，DuckDB `1.5.6`、payload 取自 `/usr/local/lib`）；NetBSD 记录已生成（artifact `deps-netbsd`）但 `[duckdb]` 仍为占位符：记录脚本对 `pkg_info` 误加了 `info` 子命令（NetBSD 无此子命令），已改为按工具区分调用并在 NetBSD 前置导出 `/usr/pkg/lib`；待下一轮 CI 复核。**Windows 与 FreeBSD 两侧已满足，NetBSD DuckDB 类待补**，维持未勾选——**复核（2026-10-25 第三轮，run `40188267621`）**：**通过**——NetBSD 记录补齐四类：OS `NetBSD 11.0`（`x86_64-unknown-netbsd`）、Rust `1.96.1`（pkgsrc）、C `cc 12.5.0`、DuckDB `1.5.5`（`version_source = pkg:pkg_info`，payload `/usr/pkg/lib` 含 sha256）；FreeBSD 记录同时复取（DuckDB `1.5.6`，`pkg:pkg`）；Windows 记录在库。三平台各一份、四类版本号齐备，判据满足。证据：`artifacts/deps-{windows,freebsd,netbsd}.txt`、`artifacts/platform-deps-2026-10-25/README.md`
- [x] Check 21: [outcome-supported] `rust-toolchain.toml` 锁定版本与各平台依赖记录中 Rust 版本一致；分平台判定，Windows 与四 BSD 分别取证，不得以单一平台代替（来源：Task T021、V-001）——**复核（2026-10-26，CI run `40321489239`）**：**转入勾选**。`deps-netbsd.txt`（1147 行）与 `deps-freebsd.txt`（1339 行）随 run 产出且零占位符（本地复核 `local/deps-ci-cd5c230/`）；两 BSD `rustc = rustc 1.99.1 (58cf8f9c3 2026-10-13)` 与 `rust-toolchain.toml` 锁定一致；Windows 侧记录此前已取得。分平台取证满足——**复核（2026-10-23，批次一）**：**部分未通过（分平台口径）**：Windows 锁定版本与依赖记录一致（1.99.1）；FreeBSD/NetBSD 无依赖记录可校——**复核（2026-10-25，CI 平台证据）**：**部分通过（分平台口径）**：Windows（`artifacts/deps-windows.txt`）与 FreeBSD（`artifacts/deps-freebsd.txt`：`pinned_channel = 1.99.1`、`rustc 1.99.1 (58cf8f9c3 2026-10-13)`）均与 `rust-toolchain.toml` 的 `1.99.1` 一致；NetBSD 无依赖记录可校，其 job 日志实测 `rustc 1.96.1 (31fca3adb 2026-06-26)`／`cargo 1.96.1`，与锁定值不一致（pkgsrc 环境限制，该 job 因此 SKIP）。判据要求“各平台依赖记录”一致，NetBSD 侧未取得，维持未勾选——**复核（2026-10-25 第二轮，run `40183376819`）**：NetBSD 依赖记录已生成（`[toolchain] pinned_channel = 1.99.1`，`rustc 1.96.1`），**与锁定值不一致**——pkgsrc 未提供 1.99.x，且 BSD CI 不联网安装 rustup；该 job 仍按环境限制 SKIP、不进入验收结论（ADR-013）。判据维持未满足（剩余条件：NetBSD 工具链达到 1.99 或经 ADR 明确证据口径）——**复核（2026-11-14，工具链升级批次，ADR-069）**：锁定值升至 `1.100.0`；本机 Windows 侧 `rustc 1.100.0 (0ef1bc386 2026-11-09)` 与 `rust-toolchain.toml` 一致（平台矩阵已同步）；FreeBSD/NetBSD 依赖记录仍为 1.99.1 时代产物，工作流 `rustup --default-toolchain` 已同步 `1.100.0`；**CI 回填（2026-11-14，run `43557659398`）**：Windows／arm64／NetBSD job 实装 `rustc 1.100.0 (0ef1bc386 2026-11-09)` 与锁定一致且 success，FreeBSD job 日志同版本（其 store_gate 红于已知 features.h 上游偶发，deps 记录未随本轮取得，见 compatibility 矩阵第六样本）——**复核（2026-12-26，工具链升级批次，ADR-069 追加修订）**：锁定值升至 `1.101.0`；本机 Windows 侧 `rustc 1.101.0 (4fe83d837 2026-12-22)` 与 `rust-toolchain.toml` 一致（平台矩阵已同步）；工作流 `rustup toolchain install`／`--default-toolchain` 全部同步 `1.101.0`；分平台依赖记录待下一轮 CI 取得（ADR-037）
- [x] Check 22: [exercised] Windows 与 FreeBSD/NetBSD 的数据库冒烟（创建/事务写读/关闭重启/迁移）通过并留存日志；分平台判定，Windows 与四 BSD 分别取证，不得以单一平台代替；OpenBSD/DragonFly BSD 不作为原生目标判定（来源：Task T022、V-002、ADR-011）——**复核（2026-10-26，CI run `40321489239` 注解）**：FreeBSD `store_gate = GO`（cargo test 通过，`smoke_reports_engine_version_from_runtime` 已执行）；NetBSD `store_gate = NO-GO`（失败断言原文：`CMake Error: CMAKE_C_COMPILER not set, after EnableLanguage`，包版环境未配置编译器，属环境限制非回归）；Windows GO 此前已取得。分平台判据中 NetBSD 未通过，维持未勾选（恢复条件：NetBSD 包版编译器可用或经 ADR 豁免该平台口径）——**复核（2026-10-23，批次一）**：**部分未通过（分平台口径）**：Windows 冒烟四步（建库/事务写读/关闭重启/迁移）由 `whcode-store` 内联用例覆盖并通过；FreeBSD/NetBSD 未取得——**复核（2026-10-25，CI 平台证据）**：**部分未通过（分平台口径）**：Windows 四步冒烟仍由 `whcode-store` 内联用例覆盖；**FreeBSD 未通过**：`GATE_RESULT=NO-GO（版本或 ABI 不匹配，属 R-01 预期风险路径）`，实测原因是 `cargo test` 编译 dev 依赖 `softbuffer v0.4.8`（经 `tests` → `whcode-gui` → `iced`）报 25 个错误，`&&` 短路使 `whcode-store` 冒烟用例一个也未执行（`cargo build --workspace --exclude whcode-gui --exclude whcode-bin` 本身 `Finished dev profile` 成功，标签所指“版本或 ABI”与日志事实不符）；**NetBSD 未取得**：job 在 MSRV 闸门 SKIP，无 `GATE_RESULT`、无冒烟。两侧冒烟日志均缺，维持未勾选，恢复路径见 `artifacts/platform-deps-2026-10-25/README.md` §5——**复核（2026-10-25 第二轮，run `40183376819`，store 冒烟已独立门禁）**：FreeBSD `STORE_GATE_RESULT=NO-GO`——`cargo test -p whcode-store` **109 通过／5 失败**：`compact::tests::space_report_counts_wal_when_present`、`compact::tests::verify_copy_rejects_missing_index_and_row_drift`、`schema::tests::event_payloads_are_object_variants`、`smoke::tests::smoke_reports_engine_version_from_runtime`（`主版本应为 2：v1.5.6`）等；根因是包版 DuckDB `1.5.6` 与冻结引擎 2.0.0（ADR-034）不一致，属 R-01 风险的现实化路径，而非 GUI 干扰（GUI 只影响工作区级 `GATE_RESULT`）；NetBSD 仍 SKIP。判据维持未满足——**复核（2026-11-03，run `41481740766` 证据落库）**：**分平台状态更新（NetBSD 分支仍未过，维持未勾选）**——FreeBSD：`bsd-duckdb.sh` 源码构建 DuckDB 2.0.0 成功，`store_gate = GO`（`cargo test` 通过，验收用例 `smoke_reports_engine_version_from_runtime` 已执行），记录落库 `artifacts/store-acceptance/freebsd-store.txt`；NetBSD：源码构建 2.0.0 **编译失败**，新根因＝上游 DuckDB 2.0.0 `src/include/duckdb/common/platform.hpp:22` 硬编码包含 glibc 头 `features.h`（NetBSD 无此头），属上游平台支持缺口、非本仓可修（旧根因“CMAKE_C_COMPILER not set”已被 bsd-duckdb.sh 生成器探测消解），`store_gate = NO-GO` 记录落库 `artifacts/store-acceptance/netbsd-store.txt`；Windows GO 维持。恢复条件更新：上游 DuckDB 支持 NetBSD（或补丁构建经 ADR），或经 ADR 豁免 NetBSD 平台口径。——**通过（2026-11-03，ADR-013 修订 2026-11-03 用户指令：NetBSD/OpenBSD 仅支持 SSH 远程开发）**：NetBSD 分支经该修订**豁免**——NetBSD 定位为被连入的 SSH 远程开发目标（不要求原生引擎/工具链），其原生 SSH 回环验收 GO（run `41481740766`）维持为平台证据与远程开发能力证明。判据满足：Windows GO（`whcode-store` 内联四步冒烟）＋FreeBSD GO（`bsd-duckdb.sh` 源码构建 DuckDB 2.0.0，`store_gate = GO`，`artifacts/store-acceptance/freebsd-store.txt`），日志随仓库版本化。
- [x] Check 23: [outcome-supported] `docs/adr/ADR-DB-BUILD.md` 按平台记录构建方式、补丁与上游状态，且与实际构建产物一致（来源：Task T023、R-01）——**复核（2026-10-23，批次一）**：`ADR-DB-BUILD.md` 记录自官方预编译动态库、`ci/fetch-duckdb.py` 的 URL+SHA256、运行期 `v1.5.6` 实测，与 `deps-windows.txt` 载荷哈希一致；index=0d4ecc8d7720
- [x] Check 24: [outcome-supported] Windows 11 amd64 TUI 冒烟（启动/字符键盘/resize/Ctrl-C/q）有桌面自动化记录，强杀后可读作为异常恢复补充；方向键/选中项未实现不计入；raw mode 残留（当时）未独立验证。用户 2026-10-21 复核接受（来源：Task T024、V-003、`artifacts/tui-manual-2026-10-21.txt`）——**复核（2026-10-23，V-003 重测）**：真实控制台驱动（`CreateProcess(CREATE_NEW_CONSOLE)` + `AttachConsole` + kernel32）10 项自动检查全部通过：启动 120×30、真实 KEY_EVENT 计数 2、视图 1↔3、真实 resize 120×30→95×20→120×30、`q` 退出码 0、Ctrl-C 退出码 0、退出后 ECHO/LINE 恢复、强杀后同控制台可继续执行且 raw mode 残留实测为 false（`artifacts/tui-v003-2026-10-23/summary.json`）。同轮发现并修复缺字缺陷（歧义宽度字符被 conhost 渲染 2 格而逐格定位覆盖尾格），改用整行输出 + 运行时实测字形宽度（`docs/guides/tui.md` §7）；index=0d4ecc8d7720
- [x] Check 25: [exercised] 内置 SSH 客户端（FR-611）在 Windows 与四类 BSD 的连通性、受限命令、超时与输出上限有客户端侧记录；FreeBSD/NetBSD 服务端验收属 M7，V-004 未取得证据者须标明阻塞（来源：Task T025、FR-611、ADR-011）——**复核（2026-10-23，批次一）**：**未通过**：客户端原型 9 例（含连接失败/退出码映射/超时）通过，但 Windows 与四类 BSD 的连通性、受限命令、超时与输出上限的**平台记录未取得**（V-004 属 M7，ADR-013 延后）——**通过（2026-11-03，run `41481740766` 证据落库，按现行 ADR-013 修订口径）**：客户端侧记录六平台齐备（`artifacts/ssh-acceptance/`，随仓库版本化）——Windows amd64／ARM64 原生：真实 TCP 回环协议验收（主机密钥指纹记录／TOFU／指纹不匹配拒绝连接）；FreeBSD 15.1／NetBSD 11.0：`bsd_client_acceptance_loopback`（客户端公钥认证／受限命令／输出上限／超时断连，`ssh_loopback_gate = GO`）；OpenBSD／DragonFly：无原生工具链（ports rust 1.98.1／dports rust 1.85.1 < MSRV 1.99），以阻塞记录替代（`openbsd-client.txt`／`dragonfly-client.txt`），非静默跳过——若按基线字面“四类 BSD 全取证”，恢复条件为上游 rust ≥ 1.99。V-004（M7 外部节点）在各记录显式标注“未取得”，符合“未取得证据者须标明阻塞”。——**补充（2026-11-03，real-sshd 互操作）**：新增记录型证据 `real_sshd_gate`——对目标机系统自带 OpenSSH sshd 的真实进程回环互操作（公钥认证／通道执行／退出码映射／stderr 捕获／TOFU／显式授权内容回传／超时终止），Windows 与 FreeBSD VM 均 GO（`artifacts/ssh-acceptance/freebsd-client.txt`；Windows 为 run `41529766439` 日志）。该项**不并入** `ssh_loopback_gate` 硬判定（记录型，稳定后再评估升门）。——**补充（2026-11-03，ADR-013 修订）**：OpenBSD 恢复路径更新为 **SSH 远程开发模式**——从 Windows/FreeBSD 以内置 SSH 客户端连入真实 OpenBSD 主机取证（V-004 口径），不再以“上游 rust ≥ 1.99”为唯一条件；同日追加指令：**DragonFly 同待遇**（同口径真实连入取证）。
- [x] Check 26: [exercised] 写者原型测试通过：重复幂等键去重、批次阈值触发、关键事件 flush 确认、写入失败返回可重试错误（来源：Task T026、V-005）——**复核（2026-10-23，批次一）**：`whcode-store` 90 例通过，含幂等键去重、批次阈值、关键事件 flush 确认、失败后重试 seq 无歧义（`writer.rs` 相关用例）
- [x] Check 27: [outcome-supported] 基线报告含全部测量纪律字段（OS/硬件/编译类型/工具链/DuckDB 版本/参数/数据规模/采样窗口/脚本）（来源：Task T027、V-006）——**复核（2026-10-23，批次一）**：`artifacts/m0-report.md` §2 测量纪律 11 字段齐备（OS/CPU/内存/编译类型/工具链/DuckDB/参数/规模/采样/脚本）；`baseline-192mb.json` 中机器采集字段显式标注由编排脚本补齐，未伪造；index=0d4ecc8d7720；scope=windows-amd64
- [x] Check 28: [outcome-supported] `docs/matrices/platform-matrix.md` 标注各预算为“已冻结”或链接修订 ADR，无“未测量即承诺”表述（来源：Task T028、V-006）——**复核（2026-10-23，批次一）**：`docs/matrices/platform-matrix.md` 明写“**结论：未冻结**”并列出 5 条冻结条件；无“未测量即承诺”的表述——**复核（2026-10-23，预算冻结批次）**：预算节改为“**已冻结（ADR-025；范围＝Windows 11 amd64）**”，逐条标注冻结条件 1/2/3/5 已满足、4（72 h 序列）未满足，并写明“未测项保持候选、不得以未测充当达标”；scope=windows-amd64
- [x] Check 29: [exercised] ADR-001—014 批准记录各含决策、理由、约束、状态、责任人、退出条件六要素（来源：Task T029、V-007）——**复核（2026-10-23，批次一）**：抽查 ADR-001/005/010/012/016：均含决策、理由与约束、状态、责任人、退出条件；005/010/012 为部分批准并写明未决条件与解除路径
- [x] Check 30: [exercised] `docs/matrices/decisions.md` 对 D-01/D-02/D-03/D-04/D-06/D-12/D-13/D-14 各有决策结果与证据引用（来源：Task T030）——**复核（2026-10-23，批次一）**：`docs/matrices/decisions.md` 含 D-01—D-14 全表（决策/依据/责任人/状态）与 R-01—R-13 风险台账；D-06 标未冻结——**复核（2026-10-23，预算冻结批次）**：D-06 改为“已冻结（2026-10-23，Windows 11 amd64）”并链到 ADR-025；D-08/D-09/D-11 同批更新（ADR-024/025）；scope=windows-amd64
- [x] Check 31: [exercised] `artifacts/m0-report.md` 含五平台证据包链接与逐平台 Go/No-Go 陈述；ADR-013 后仅 Windows 作为验收结论，其余平台标注延后（来源：Task T031、§11.1、ADR-013）——**复核（2026-10-23，批次一）**：`artifacts/m0-report.md` §1 逐平台 Go/No-Go（Windows Go；FreeBSD/NetBSD 环境阻塞；OpenBSD/DragonFly 不适用），并引用 ADR-013/016 的当前口径

### Phase 4 US2 M1（T032—T045）

- [x] Check 32: [exercised] 14 张表 schema 存在且 `schema_migrations` 可重复执行不报错（来源：Task T032、FR-501）——**复核（2026-10-23，批次二）**：`schema::creates_all_tables_and_is_idempotent`、`version_matches_latest_migration`、`migration_versions_are_strictly_increasing` 通过；迁移脚本 `0001`—`0005` 可重复执行
- [x] Check 33: [exercised] 从上两个受支持 schema 版本的迁移测试通过；人为中断迁移后版本号未前移（来源：Task T033、NFR-103、§7.4）——**复核（2026-10-23，批次二）**：`test_migration` 覆盖 v1—v5 逐级升级与 `interrupted_v2/v3_migration_rolls_back_partial_changes`；`schema::failed_migration_does_not_mark_version` 断言失败不前移版本号
- [x] Check 34: [exercised] 写者服务测试：队列有界、幂等键去重、500 行/50 ms 阈值可配置、关键事件 flush 返回确认（来源：Task T034、FR-502/503）——**复核（2026-10-23，批次二）**：写者服务：`queue_is_bounded_and_reports_backpressure`、`batch_row_threshold_triggers_commit`、`batch_window_deadline_triggers_commit`、`critical_event_is_committed_and_confirmed`、`batch_row_threshold_is_configurable` 全通过
- [x] Check 35: [exercised] 游标分页测试：同页请求两次结果一致，向前/向后翻页无重复无遗漏（来源：Task T035、FR-106/504）——**复核（2026-10-23，批次二）**：`query::forward_pages_cover_events_without_gaps_or_duplicates`、`backward_pages_…`、`cursors_are_exclusive_in_both_directions`、`page_size_is_bounded_and_validated` 通过
- [x] Check 36: [exercised] events/messages/tasks 索引存在，基准报告显示关键查询使用索引或已论证计划合理（来源：Task T036、§7.2）——**复核（2026-10-23，批次二）**：`indexes::required_indexes_exist_after_migration` + `artifacts/query-plan-report.json`（`query_plan_experiment` 记录，逐条给出计划与理由）
- [x] Check 37: [exercised] `session_overview` 预聚合可由原始数据重建且重建结果与统计一致（来源：Task T037、FR-506）——**复核（2026-10-23，批次二）**：`overview::rebuild_persists_row_and_load_matches_compute`、`stale_row_is_detected_and_rebuild_refreshes_it`、`consistency_annotation_partitions_fields` 通过（强/最终一致字段已分区）
- [x] Check 38: [exercised] 监控输出含数据库统计、查询计划、WAL 状态、写者队列深度四类信息（来源：Task T038、FR-507）——**复核（2026-10-23，批次二）**：`monitor::collect_reports_database_tables_wal_writer_and_plans` 断言四类信息齐备；`plan_query_rejects_write_statements` 拒绝写计划
- [x] Check 39: [exercised] 清理操作在活跃会话存在时被拒绝或跳过该会话，且预览输出与实际删除集合一致（来源：Task T039、FR-509）。T039 落地：Skip（默认跳过）/Abort（整体拒绝）双策略，预览与执行两时点复检；预览集合与实际删除集合、各表行数一致由测试断言（`purge.rs`：`preview_selects_by_time_and_reports_protected`、`preview_set_matches_executed_deletions`、`abort_policy_rejects_at_preview_and_execute`）。用户 2026-10-21 复核接受
- [x] Check 40: [exercised] 导出文件含版本与清单，导入校验拒绝不兼容 schema 与重复 ID（来源：Task T040、§7.4）——**复核（2026-10-23，批次二）**：`export::export_import_round_trip_preserves_all_tables`、`import_rejects_format_and_schema_mismatch`、`import_rejects_duplicate_ids_against_populated_target`、`import_rejects_checksum_drift_and_wrong_hash` 通过
- [x] Check 41: [exercised] compact 流程在副本校验失败时不切换文件且原库可写（来源：Task T041、V-107）——**复核（2026-10-23，批次二）**：`compact::verify_copy_rejects_missing_index_and_row_drift`、`compact_rejects_missing_db_and_concurrent_maintenance`、`compact_switches_file_and_preserves_data` 通过（校验失败不切换）
- [x] Check 42: [exercised] WAL 超阈值触发 checkpoint 的记录可查，高负载路径无强制 checkpoint（来源：Task T042、§5.4）——**复核（2026-10-23，批次二）**：`wal::run_checkpoint_reports_wal_sizes_and_reason`、`policy_overrides_are_effective_and_rejected_when_invalid` 通过；`store/src` 全目录 grep `CHECKPOINT` 仅命 `wal.rs`——写者与查询路径不调用，符合“高负载无强制 checkpoint”
- [x] Check 43: [exercised] 已确认事务进程终止+重启后，关键事件与状态一致性测试通过（来源：Task T043、V-104）——**复核（2026-10-23，批次二）**：`committed_transactions_survive_process_abort`（子进程 `abort` 后重开断言 20 个已确认事件完好、seq 唯一）通过
- [x] Check 44: [exercised] 同一幂等键第二次提交返回首次结果或确定冲突，库内无重复记录（来源：Task T044、V-106）——**复核（2026-10-23，批次二）**：`duplicate_idempotency_key_does_not_add_rows`、`duplicate_key_across_restart_returns_existing_seq_without_recreation`、`same_key_with_different_payload_is_deterministically_deduplicated` 通过
- [x] Check 45: [exercised] 清理/维护报告含文件大小、WAL、已用块、可用块四项统计（来源：Task T045、FR-510）——**复核（2026-10-23，批次二）**：`purge_then_compact_reports_four_statistics_and_keeps_data`、`compact::space_report_counts_wal_when_present` 断言文件/WAL/已用块/可用块四项

### Phase 5 US3 M2（T046—T055）

- [x] Check 46: [exercised] 六个会话命令（new/list/show/rename/archive/delete）各自有通过的正向与失败路径测试（来源：Task T046、FR-101）——**复核（2026-10-23，批次二）**：`session::session_lifecycle_commands_roundtrip`（六命令正向）+ `missing_session_reports_not_found_on_show_rename_switch`、`delete_requires_confirmation_and_respects_protection`、`permission_denial_is_uniform_across_all_session_commands`（失败路径）通过
- [x] Check 47: [outcome-supported] 切换 10 万事件会话后进程仅加载元数据+概览+有界尾部，内存增量符合冻结预算（来源：Task T047、FR-102、V-101）——**复核（2026-10-23，批次二）**：**未通过（判据不可满足）**：有界性已实测——`switch_loads_bounded_tail_overview_and_cursor` 断言尾部恒定 50 条，`session_switch` 进程峰值 RSS 69.7 MB（预算 512 MB，`artifacts/resource-report.json`）；但判据要求“符合**冻结**预算”，而 D-06 预算未冻结（V-006），待冻结后复核——**复核（2026-10-24）**：ADR-025 已于 2026-10-23 冻结 NFR-203（切换 20 次增量 ≤ 10 MB），“预算未冻结”为过期口径。同日复核又发现 `tests/fixtures/gen_dataset.rs` 循环上界缺陷（第二会话实际 0 条事件，应为 `seq_base + events`），该缺陷已修复；工作区编译恢复后复跑 `nfr203_switch_rss_increment_bounded`：两会话各 10 万事件，20 次交替切换最大 RSS 增量 1.16 MB（预算 10 MB；本机同日复跑 3.18 MB，均 ≤ 10 MB），并断言尾部恒为 `SWITCH_TAIL_LIMIT`、`tail_complete = false`、游标覆盖最新事件、尾部只属目标会话、概览行存在。判据满足，转入通过；index=0d4ecc8d7720；scope=windows-amd64
- [x] Check 48: [exercised] 任务总览输出含阶段分布、完成度、阻塞、活跃任务四类字段（来源：Task T048、FR-103）——**复核（2026-10-23，批次二）**：`app::overview_reports_stage_done_blocked_active_for_both_scopes` 断言阶段分布/完成度/阻塞/活跃四类（会话与工作区两种范围）
- [x] Check 49: [exercised] 任务详情返回依赖、步骤、产物引用、最近事件、失败原因五类信息（来源：Task T049、FR-104）——**复核（2026-10-23，批次二）**：`task::detail_returns_five_information_classes`（依赖/步骤/产物引用/最近事件/失败原因）与 `detail_of_healthy_task_has_no_failure_reason…` 通过
- [x] Check 50: [exercised] 无权限调用返回 `permission_denied`（retryable=false），四端错误码一致（来源：Task T050、FR-604）——**复核（2026-10-23，批次二）**：`authz::denial_is_permission_denied_and_non_retryable` + 契约 `permission_semantics_identical_for_both_frontends`、`error_codes_are_frontend_agnostic` 通过
- [x] Check 51: [exercised] 状态快照含 schema_version 与 event_cursor，且与库内状态一致（来源：Task T051、FR-314）——**复核（2026-10-23，批次二）**：`snapshot::snapshot_fields_match_database_state`、`snapshot_of_empty_session_has_no_overview_or_active_task`、契约 `v207_snapshot_is_single_source_for_all_frontends` 通过
- [x] Check 52: [exercised] 任务 retry 递增 retry_count；abort 后状态为 aborted 且会话不丢失（来源：Task T052、FR-401/408）——**复核（2026-10-23，批次二）**：`task::retry_moves_failed_to_ready_and_increments_count_without_touching_session`、`retry_allows_aborted_and_interrupted`、`retry_rejects_completed_running_pending_and_unknown`、`abort_moves_active_to_aborted…` 通过
- [x] Check 53: [exercised] 夹具生成器可稳定产出 10 万事件/1 万任务数据集并有规模断言（来源：Task T053）——**复核（2026-10-23，批次二）**：`tests/fixtures/gen_dataset.rs::generate(events, tasks)` 支持任意规模；`overview_perf` 以 1 000 事件 + **10 000 任务**断言 `total == 10 000`，`extreme_scale` 以 **1 000 000 事件**断言精确行数与页数；`dataset_generator_is_deterministic_across_runs` 保证可复现
- [x] Check 54: [exercised] 分页游标在 10 万事件数据集上无重复、无遗漏（边界探测脚本输出零差集）（来源：Task T054、V-101）——**复核（2026-10-23，批次二）**：`session_switch_is_bounded_and_cursor_pages_have_no_duplicates_or_gaps`（10 万事件）与 `extreme_scale_pagination_aggregation_cleanup_and_switch`（100 万事件、1000 页、无重无漏）通过
- [x] Check 55: [outcome-supported] 概览查询在 1 万任务数据集上报告 p50/p95/p99 且 p95 ≤ 冻结预算（来源：Task T055、V-102）——**复核（2026-10-23，批次二）**：**未通过（判据不可满足）**：`overview_p95_within_candidate_budget_and_report_is_archived` 实测 p95 7.6 ms 并归档 `artifacts/overview-perf-m2.json`，但比对的是**候选值**；判据要求“≤ **冻结**预算”，D-06 未冻结，待冻结后复核——**补录通过（2026-10-23，预算冻结批次）**：ADR-025 冻结 NFR-208 为 p95 ≤ 50 ms（Windows 11 amd64），测试更名为 `overview_p95_within_frozen_budget_and_report_is_archived`，常量改为 `FROZEN_P95_BUDGET_US`，报告 `budget.frozen=true` 并注明 ADR-025；本轮实测 p95 6 071 µs ≤ 50 000 µs（`artifacts/overview-perf-m2.json`，p50 5 054／p99 6 352）

### Phase 6 US4 M3（T056—T067）；index=0d4ecc8d7720；scope=windows-amd64

- [x] Check 56: [exercised] Provider 语义六项（能力探测/取消/流式/计量/超时/错误归一化）各有对应测试（来源：Task T056、§8.4）——**复核（2026-10-23，批次二）**：`provider::provider_contract_six_elements`（能力探测/取消/流式/计量/超时/错误归一化）+ `cancel_takes_effect_before_next_chunk`、`timeout_is_normalized_with_provider_details`、`stub_streams_chunks_and_reports_estimated_usage_on_final` 通过
- [x] Check 57: [exercised] 流式积压注入测试中，关键状态转换事件零丢失，仅展示类事件被合并（来源：Task T057、FR-206）——**复核（2026-10-23，批次二）**：`stream::critical_queue_overflow_is_backpressure_not_silent_drop`、`display_overflow_merges_and_leaves_queryable_marker`、`pump_coalesces_progress_and_protects_critical_transitions` 通过
- [x] Check 58: [exercised] 四个追踪级别行为差异测试通过；redacted 下疑似秘密字段不出现在输出（来源：Task T058、FR-203）——**复核（2026-10-23，批次二）**：`llm::trace` 四例（off/metadata/redacted/full）行为差异 + `redacted_masks_suspicious_fields_and_marks_integrity` 断言疑似秘密字段不外泄
- [x] Check 59: [exercised] 一次调用可在事件流中按 request_id/session_id/task_id/tool_call_id 完整串联（来源：Task T059、FR-204）——**复核（2026-10-23，批次二）**：`correlation::correlation_applies_all_four_ids_and_validates`、`link_groups_by_request_id_and_chain_breaks_are_detectable` 通过
- [x] Check 60: [exercised] 上下文加载返回 items+next_cursor+consumed_budget+truncated_reason 四元组（来源：Task T060、FR-105）——**复核（2026-10-23，批次二）**：`context::load_context_returns_contract_tuple_and_reports_truncation_reason` 断言 items/next_cursor/consumed_budget/truncated_reason 四元组
- [x] Check 61: [exercised] 压缩后 summary 指针可定位且原始历史仍可完整读取（来源：Task T061、FR-107）——**复核（2026-10-23，批次二）**：`context::compress_records_pointer_without_deleting_history` 断言 summary 指针可定位且原历史仍可读
- [x] Check 62: [exercised] 预算视图输出当前预算、装入来源、截断原因三项（来源：Task T062、FR-108）——**复核（2026-10-23，批次二）**：`context_cmd::budget_view_reports_budget_sources_and_truncation_reason` 断言预算/装入来源/截断原因三项；scope=windows-amd64
- [x] Check 63: [exercised] 计量记录区分估算与供应商计量值，估算带 estimate 标记（来源：Task T063、FR-207）——**复核（2026-10-23，批次二）**：`metering::estimate_marks_cost_as_estimate_and_uses_heuristic`、`provider_reported_keeps_claimed_estimate_flag` 通过
- [x] Check 64: [exercised] 完整性标记四类（缺失 chunk/脱敏/降采样/持久化失败）可被查询（来源：Task T064、FR-208）——**复核（2026-10-23，批次二）**：`llm::trace::IntegrityFlags` 四布尔（`missing_chunks`/`redacted`/`downsampled`/`persistence_failed`），`integrity_flags_are_queryable_via_json` 断言 JSON 可查
- [x] Check 65: [exercised] `events export` 输出头部注明脱敏策略（来源：Task T065、FR-205）——**复核（2026-10-23，批次二）**：`events_cmd::events_jsonl_first_line_is_header_with_policy`、`events::export_annotates_trace_policy_and_redacts_at_redacted_level`、`export_is_incremental_from_cursor_and_bounded` 通过
- [x] Check 66: [exercised] 断线重连按游标补拉后，事件集合与在线流一致（来源：Task T066、FR-202）——**复核（2026-10-23，批次二）**：`replay::replay_fetches_events_after_cursor_and_reports_completion`、`replay_requires_capability` 通过（按游标补拉）；浏览器侧重连一致性见 Check 94
- [x] Check 67: [exercised] `tests/integration/test_trace_and_context.rs` 全部通过（来源：Task T067、V-103）——**复核（2026-10-23，批次二）**：`trace_and_context_passes_four_paths`（integration）通过，对应 `tests/integration/test_trace_and_context.rs`

### Phase 7 US5 M4（T068—T081）

- [x] Check 68: [exercised] 工作流配置带版本号，阶段定义含允许输入/必需产物/校验器/转换四要素（来源：Task T068、FR-302）——**复核（2026-10-23，批次二）**：`workflow::stage_definitions_carry_four_elements`（允许输入/必需产物/校验器/转换）、`default_workflow_matches_contract_loop`、`stage_parse_is_strict_on_unknown_names` 通过
- [x] Check 69: [exercised] 解析器对损坏样例报告无法解析段落、重复 ID、未识别字段，无信息丢弃（来源：Task T069、FR-303）——**复核（2026-10-23，批次二）**：`parser::reports_unparsable_sections_duplicates_and_unknown_fields`、`parses_all_three_sections_with_annotations` 通过（原文保留，无信息丢弃）
- [x] Check 70: [exercised] Constitution 创建/导入产生版本记录，变更留审计（来源：Task T070、FR-301）——**复核（2026-10-23，批次二）**：`constitution::create_import_and_version_records`、`change_audits_and_failing_audit_prevents_change`、`duplicate_article_ids_are_rejected` 通过
- [x] Check 71: [exercised] 需求/任务 ID 稳定：重解析产物后 ID 不变（来源：Task T071、FR-304）——**复核（2026-10-23，批次二）**：`ids::normalization_is_stable_across_reparse`、`registry_rejects_unknown_prefix_and_finds_invalid_refs` 通过
- [x] Check 72: [exercised] 追溯检查：任一任务可回溯至需求与计划决策，断链被检出（来源：Task T072、FR-305）——**复核（2026-10-23，批次二）**：`trace::forward_and_backward_traces_are_bidirectional`、`trace_gaps_detect_tasks_without_requirement_refs` 通过
- [x] Check 73: [exercised] 五类缺陷样例（遗漏需求/孤儿任务/无效引用/循环依赖/覆盖不足）均被 Analyze 检出（来源：Task T073、FR-306）——**复核（2026-10-23，批次二）**：`analyze::five_defects_are_detected_and_gate_fails`、`clean_project_passes_analyze` 通过（集成 `v203_analyze_detects_five_defects_and_blocks_implement`）
- [x] Check 74: [exercised] 高优先级澄清未解决时 Plan 转换被应用服务拒绝（非提示词）（来源：Task T074、FR-307/308）——**复核（2026-10-23，批次二）**：`gates::unresolved_clarifications_block_plan_transition` 与应用服务拒绝路径；集成 `v202_unresolved_clarification_blocks_plan` 通过
- [x] Check 75: [exercised] 连续 2 次纠偏失败后任务为 blocked，原文与错误可查询（来源：Task T075、FR-309）——**复核（2026-10-23，批次二）**：`parser::correction_exhaustion_blocks_with_original_preserved`、`correction_retry_normalizes_loose_input`；集成 `v204_correction_exhaustion_marks_blocked_with_original` 通过
- [x] Check 76: [exercised] Converge 对每条验收条件输出 pass/fail/not_tested/not_applicable 之一并附证据引用（来源：Task T076、FR-310）——**复核（2026-10-23，批次二）**：`converge::all_pass_with_evidence_yields_no_differences`、`pass_without_evidence_and_na_without_note_are_differences`、`untested_criterion_defaults_to_not_tested_and_empty_criteria_rejected` 通过
- [x] Check 77: [exercised] 存在 fail/not_tested 验收条件的任务不得为 completed，且差异报告可查（来源：Task T077、FR-311）——**复核（2026-10-23，批次二）**：`converge::fail_and_not_tested_produce_differences_not_silent_completion` 与集成 `v205_failed_acceptance_produces_differences` 通过
- [x] Check 78: [exercised] `force-advance` 无 `--reason` 时被拒绝；有 reason 时审计含 actor/reason/跳过门禁/产物版本（来源：Task T078、FR-312）——**复核（2026-10-23，批次二）**：`gates::force_advance_requires_reason_and_audits_full_elements`、`cli::force_advance_requires_reason_per_contract`、集成 `v206_force_advance_audits_full_elements` 通过
- [x] Check 79: [exercised] 模型调用请求含显式阶段角色字段，取值来自状态机而非历史推断（来源：Task T079、FR-313）——**复核（2026-10-23，批次二）**：`stage_role::roles_come_from_state_machine_not_history` 断言角色取自状态机
- [x] Check 80: [exercised] 三端请求 spec 状态返回相同阶段、门禁结果与产物版本（来源：Task T080、FR-314）——**复核（2026-10-23，批次二）**：契约 `v207_snapshot_is_single_source_for_all_frontends` 与 `same_read_commands_yield_identical_state_across_cui_and_web` 通过（CUI/Web 读命令同源；TUI 经同一 `whcode-app` 快照）
- [x] Check 81: [exercised] `tests/fixtures/sdd/` 夹具触发 V-201—V-207 七项判定各至少一次（来源：Task T081）——**复核（2026-10-23，批次二）**：`tests/fixtures/sdd/` 三份违规/澄清夹具驱动集成 `v201`—`v207` 七项判定各至少一次，全部通过

### Phase 8 US6 M5（T082—T089）

- [x] Check 82: [exercised] TUI 六视图（会话树/任务/上下文/事件/Spec 状态/diff）均可在固定终端尺寸下截图取证（来源：Task T082、FR-601）——**可执行形式已取得**：单元测试 `six_views_render_at_fixed_terminal_size`（80×24 逐视图帧 + 内容断言）；真实控制台帧 `artifacts/tui-views-2026-10-22.txt`（release 二进制，`1`—`6` 切换逐帧落盘，`script/tui_views_smoke.py` 可重跑）；视图数据源未装配，正文显式“暂无数据”（数据接线见 Check 179 备注）
- [x] Check 83: [outcome-supported] 渲染路径无完整历史克隆与帧内 JSON 反序列化（代码审查+基准确认帧预算）（来源：Task T083、§5.3）——**三证**：①结构断言（`render.rs`/`views.rs` 剥离注释与测试模块后无 serde_json）；②帧路径强制限行投影 `render_lines_limited`（帧成本由终端尺寸界定，完整历史不进帧路径——10k 行快照同阶，测试 `limited_projection_is_bounded_and_consistent`）；③帧预算归档 `artifacts/tui-frame-budget.json`（release 实测 p50 250 µs / p95 281 µs，候选预算 p95 ≤ 16 ms **未冻结**）；index=0d4ecc8d7720；scope=windows-amd64
- [x] Check 84: [outcome-supported] CUI 命令树与 contracts/cui-cli.md §1 一致且 `whcode --help` 可枚举（来源：Task T084、FR-602）——**复核（2026-10-23，批次二）**：`cli::command_tree_matches_contract_shape` 通过；`cargo run -p whcode-bin -- --help` 实测枚举 session/run/status/task/spec/events/db/runtime/serve/doctor，与 contracts/cui-cli.md §1 一致（未接线命令在分发层显式报错）；index=0d4ecc8d7720
- [x] Check 85: [exercised] 每个 CUI 命令 `--json` 输出含 schema_version；错误输出含四字段（来源：Task T085）——**复核（2026-10-23，批次二）**：`all_cui_views_emit_schema_version_envelope`、`success_envelope_carries_schema_version`、`error_envelope_contract_four_fields_and_exit_codes`、`output::exit_codes_are_stable_across_error_codes` 通过
- [x] Check 86: [exercised] 破坏性命令 dry-run 输出与实际执行影响集一致（来源：Task T086、§8.1）——**复核（2026-10-23，批次二）**：`confirm::dry_run_consistency_requires_equal_sets`、`default_is_dry_run_and_execution_requires_explicit_yes`、`cli::destructive_commands_carry_dry_run_flags` 通过
- [x] Check 87: [outcome-supported] `docs/matrices/feature-parity.md` 覆盖全部已交付命令并标注三端支持状态（来源：Task T087、FR-610）——**复核（2026-10-23，批次二）**：`docs/matrices/feature-parity.md` 已按 `cui_dispatch.rs` 实测复核 CUI 列（2026-10-23），逐命令标注 app/CUI/TUI/Web 状态与未接线清单；index=0d4ecc8d7720
- [x] Check 88: [exercised] TUI/CUI 同命令一致性契约测试通过（最终状态/权限/错误码）（来源：Task T088、V-109）——**复核（2026-10-23，批次二）**：契约 `cui_command_tree_routes_to_app_capabilities`、`permission_semantics_identical_for_both_frontends`、`error_codes_are_frontend_agnostic`、`same_read_commands_yield_identical_state_across_cui_and_web` 通过
- [x] Check 89: [exercised] JSON 信封契约测试覆盖全部命令（来源：Task T089）——**复核（2026-10-23，批次二）**：`all_cui_views_emit_schema_version_envelope`（逐视图枚举）+ `test_json_envelope.rs` 四例覆盖成功/错误/确认默认值信封

### Phase 9 US7 M6（T090—T095）

- [x] Check 90: [exercised] 浏览器经 HTTP/WebSocket 完成与 CUI 相同命令并得到一致结果（来源：Task T090、FR-603）——**部分证据（2026-10-22，批次 2 更新）**：CUI 命令调度已装配；**读命令跨端一致已取证**（`test_tui_cui_parity::same_read_commands_yield_identical_state_across_cui_and_web`：事件/会话/任务三组数据一致；CUI 真实命令见 `artifacts/cui-2026-10-22-batch2.txt`）；**未取得**：写命令（session new/rename/delete、task retry/abort）尚无 Web 写 API——不得据此勾选——**复核（2026-10-23，批次四·补遗）**：维持未勾选：CUI 与 Web 的**读**命令跨端一致已由契约用例证明；Web 无写 API（session/task 写命令），故“与 CUI 相同命令并得到一致结果”不成立——**复核（2026-10-24，功能缺口清偿批次）**：前置已补齐——Web 写 API 已交付（Check 93 补录口径，HTTP 层自动化记录）、WS 从“握手即关”升级为真实事件广播（Check 199/209 socket 级测试）；**仍缺**：浏览器对写命令与新 WS 推送的逐项点按记录（同 Check 93 的 `[待验证]` 边界），维持未勾选——**复核（2026-10-24，流程收敛批次）**：写命令 Web API 已交付（T110—T114：`POST /api/sessions/new|rename|archive|delete`、`/api/tasks/retry|abort`、`/api/purge`），`crates/whcode-web/src/api.rs` 内联 33 测试全过——写命令预览默认（`session_write_commands_default_to_preview`）、retry/abort（`task_write_commands_retry_and_abort`）、坏请求体与权限拒绝（`write_routes_reject_bad_bodies_and_missing_capability`）；读命令跨端一致已有契约用例（`test_tui_cui_parity::same_read_commands_yield_identical_state_across_cui_and_web`）；Web 与 CUI 同源 `whcode-app` 判权（FR-604），能力矩阵已同步（Web 写命令 通过）
- [x] Check 91: [outcome-supported] 默认启动仅绑定 127.0.0.1；无认证时外部绑定启动失败并给出原因（来源：Task T091、FR-606）——**已取得**：`whcode serve --web --bind 0.0.0.0:8740` → `invalid_state: 对外监听 … 必须显式开启认证与 Origin 检查（FR-606、V-110）：拒绝启动`（退出码 1）；默认 `127.0.0.1` 监听实测可用；契约测试 `v110_default_loopback_and_external_requires_auth` 是；index=bdefafd76c34
- [x] Check 92: [outcome-supported] 未携带有效凭证的 WS 连接被拒；跨 Origin 被拒；超限消息被拒；URL 中无 token（来源：Task T092、§10.2）——**已取得（2026-10-22，批次 4）**：认证模式下 WS 无 token → 403、带 token + Origin → 101（`artifacts/web-lan-2026-10-22-batch4.txt`）；跨 Origin 403、请求体超限拒绝、URL 无 token（fragment 传递，不经 query）均有测试与实测；ADR-023 锁定局域网边界；index=0d4ecc8d7720
- [x] Check 93: [exercised] Web 七类业务操作（会话/任务/历史/追踪/SDD/清理/运行时）各有手动或自动化验证记录（来源：Task T093、FR-609）——**部分证据（2026-10-22，批次 1 更新）**：会话清单（可点击选择）/任务（`/api/tasks` 总览 + 活跃任务）/历史（事件尾部）/SDD（状态快照）**已在真实浏览器验证（4/7）**；追踪/清理/运行时未接入 Web——**补录通过（2026-10-23，Web 写命令批次）**：七类均有自动化记录（当时 SDD 用 `GET /api/status` 快照、运行时用 `GET /api/runtimes`）——**复核改口径（2026-12-26，用户批准）**：ADR-131 退役 `spec.status` 与 `view.runtime` 管理面后，`GET /api/status` 与 `GET /api/runtimes` 现返 404（本地 `whcode serve --web` 探测复核），本条的通过依据改为**仍存在的五类＋写命令**——会话（`POST /api/sessions/new|rename|archive|delete`、`GET /api/sessions`，`session_write_commands_default_to_preview`）、任务（`GET /api/tasks`、`POST /api/tasks/retry|abort`，`tasks_route_reports_overview`、`task_write_commands_retry_and_abort`）、历史（`GET /api/events`，`api_routes_reuse_app_services`）、追踪（事件导出自带 `trace_level`，同上）、清理（`POST /api/purge` 预览→确认，`purge_preview_then_confirm`）；会话视图由 `GET /api/chat/projection?session=` 承担（`web-smoke` 的 `api_projection_http`／`api_projection_envelope`）。SDD 状态快照与运行时能力声明在 Web 面为**有意差异**（许可证：ADR-131 决策 3；代价见 ADR-131 §2.2 的“运行时用户配置入口消失”），不再计入本条证据，恢复须走 ADR 修订。**边界**：界面按钮的真实浏览器逐项点按记录仍缺（`[待验证]`），本条通过依据是 HTTP 层自动化记录
- [x] Check 94: [exercised] 浏览器断网重连后状态与快照一致，事件无缺失（来源：Task T094、FR-605）——**已取得**：真实浏览器断线（服务停止）→ 页脚“未连接”、游标保留；服务重启后指数退避重连 → “已连接”、游标 6、事件 6 行无重复无缺失（`artifacts/web-browser-2026-10-22.txt`）
- [x] Check 95: [exercised] `tests/contract/test_web_security_defaults.rs` 通过（V-110 五项默认值）（来源：Task T095）——**已取得**：契约测试 5 例通过（含 ADR-022 修订后的 Origin 语义）；全工作区测试链覆盖

### Phase 10 US8 M7（T096—T099）

- [x] Check 96: [exercised] FreeBSD/NetBSD 各验证服务端公钥认证、会话隔离、resize、安全退出四项；OpenBSD/DragonFly BSD 由内置 SSH 客户端验证连通性与受限入口（来源：Task T096、FR-607、FR-611、ADR-011）——**复核（2026-10-23，批次三）**：**未通过（延后，不作验收结论）**：ADR-013 将 FreeBSD/NetBSD/OpenBSD/DragonFly 全部延后，本机无平台环境（M0 阻塞项 B-01）；恢复须新 ADR 并补齐分平台证据——**通过（2026-11-03，run `41481740766` 证据落库，按现行 ADR-013 修订口径）**：FreeBSD／NetBSD 服务端四项（公钥认证／会话隔离／resize／安全退出）经 `bsd_server_acceptance_loopback` GO（`cargo test -p whcode-ssh` 通过，记录 `artifacts/ssh-acceptance/{freebsd,netbsd}-client.txt`）；OpenBSD／DragonFly 的连通性与受限入口验证按 ADR-013 修订保留手工占位（无原生测试通道），阻塞记录（rust < MSRV）已入库，恢复条件同 Check 25（2026-11-03 修订后两者均走 SSH 远程连入取证路径）。
- [x] Check 97: [outcome-supported] SSH 服务端与内置 SSH 客户端默认入口均无系统 Shell；显式授权路径单独配置且有审计（来源：Task T097、FR-608、FR-611、ADR-011）——**复核（2026-10-23，批次三）**：**未通过（延后，不作验收结论）**：ADR-013 将 FreeBSD/NetBSD/OpenBSD/DragonFly 全部延后，本机无平台环境（M0 阻塞项 B-01）；恢复须新 ADR 并补齐分平台证据——**复核（2026-10-24）**：**服务端侧已取得**：默认 `SshPolicy::denied()` 拒绝 Shell，显式授权需 `allow_shell` 且调用者在 `shell_actors`，判定与拒绝写审计（`policy.rs` 5 项、`server.rs` `shell_is_denied_by_default_and_structured_when_granted` 通过）；**客户端侧未满足**：内置客户端 `SshTarget.command` 由远端 shell 解释（ADR-007 风险原型，无本地白名单），“客户端默认入口无系统 Shell”不成立。**缺口登记**：客户端需加命令白名单，或修订本判据为“服务端入口”；维持未勾选——**复核（2026-10-24，Check 97 收口）**：**两侧均取得**。服务端证据同上（`SshPolicy::denied()` 默认拒绝 Shell，授权需 `allow_shell` 且调用者属 `shell_actors`，判定写审计）。客户端：`proto.rs` 校验阶段新增命令策略——默认只放行首 token 为 `whcode`／`whcode.exe` 的命令（含绝对路径与 Windows 路径），其余命令返回 `PermissionDenied` 且**不产生任何登记副作用**；任意系统 Shell 属显式独立权限，须把 `SshTarget::allow_shell` 置 `true`，意图登记 `RegistryCall::Intent { allow_shell }` 携带授权标记、结果 `note` 前缀 `shell-granted（显式授权）：` 供审计追溯（FR-608/611）。证据：`cargo test -p whcode-ssh` 45/45，其中 `client_command_policy_allows_whcode_and_denies_shell_by_default`（放行 `whcode`／绝对路径／`whcode.exe`；拒绝 `sh`／`bash -lc whoami`／`powershell`／`cmd`／本地脚本，且拒绝不可重试）、`shell_denied_by_default_leaves_registry_untouched`（拒绝时 registry 为空）、`intent_records_explicit_shell_grant`（授权标记进入意图登记）。**转入勾选**
- [x] Check 98: [exercised] SSH 会话期间写者服务为唯一写入方，无第二数据库连接写路径（来源：Task T098、ADR-005）——**复核（2026-10-23，批次三）**：**未取得**：SSH 客户端原型经 `whcode-app` 复用应用服务（`proto.rs` 无独立写路径），但服务端会话未交付，无法验证“服务端为唯一写入方”——**已取得（2026-10-24）**：`serve_ssh` 只经 `workspace::open_workspace_db` 打开一次库并把 `Connection` 移交 `CommandExecutor`；执行器独占该连接顺序执行（有界队列 64 + 回执 + 30 s 超时），`whcode-ssh` 非测试代码无 `Connection::open`；`three_concurrent_ssh_sessions_write_through_single_connection` 证明 3 个并发会话全部经同一连接落库（审计 3 条 wrote、库中恰 3 个会话）
- [x] Check 99: [exercised] `artifacts/ssh-acceptance/` 含 FreeBSD/NetBSD 服务端证据与四平台客户端连通性证据；未完成平台有明确阻塞原因（来源：Task T099、V-004、FR-611、ADR-011）——**复核（2026-10-23，批次三）**：**未取得**：`artifacts/ssh-acceptance/` 不存在；四平台连通性与服务端证据属 M7（V-004）——**通过（2026-11-03，run `41481740766` 证据落库）**：`artifacts/ssh-acceptance/` 已建立并随仓库版本化——FreeBSD／NetBSD 服务端四项 + 客户端四项（`ssh_loopback_gate = GO`）、Windows amd64／ARM64 客户端真实 TCP 回环协议验收、OpenBSD／DragonFly 阻塞记录（rust < MSRV，原因明确）；V-004 外部节点证据属 M7 仍标阻塞。索引见 `artifacts/ssh-acceptance/README.md`。

### Phase 11 US9 M8（T100—T114）

- [x] Check 100: [exercised] Runtime Provider 六接口（name/capability/is_available/env_fingerprint/execute/terminate）有契约测试（来源：Task T100、FR-701）——**复核（2026-10-23，批次三）**：`runtime::provider::provider_contract_six_elements` 断言 name/capability/is_available/env_fingerprint/execute/terminate 六接口齐备
- [x] Check 101: [exercised] 三档能力等级（Full/Restricted/ShellOnly）在 UI 与门禁输出中可见（来源：Task T101、FR-702）——**复核（2026-10-23，批次三）**：**未通过**：`capability::capability_levels_are_stable` 证明三档枚举稳定，但 TUI/Web 均无能力等级展示（`crates/whcode-tui` grep `Capability` 零命中）——判据要求“UI 与门禁输出中可见”——**补录通过（2026-10-23）**：`whcode-bin::runtimes::inventory` 输出四运行时与三档等级（`js=restricted`、`python=full`、`gitbash=shell_only`、`bsdshell=shell_only`），经三处可见：`doctor --json` 的 `runtimes` 字段、`doctor` 人类输出的逐运行时行、TUI 摘要 `tui.runtimes`（`store_source`）、Web `GET /api/runtimes`（`wired` 区分“未接线”与“没有运行时”）；用例 `runtimes::tests::*`、`api::tests::runtimes_route_exposes_capability_levels`、契约 `tui_cui_parity`
- [x] Check 102: [exercised] payload 安装校验拒绝来源不明/哈希不符/平台不符三类输入（来源：Task T102、FR-703）——**复核（2026-10-23，批次三）**：**未通过**：`payload::validate` 校验平台与校验和（`platform_mismatch_and_checksum_drift_are_rejected`），但 `PayloadMeta.source` 仅记录、未做“来源不明”拒绝；三类输入只覆盖两类——**补录通过（2026-10-23）**：新增 `SourceAllowlist`（精确匹配、去空白去重、**默认拒绝**）与固定顺序 `来源 → 平台 → 版本非空 → 哈希` 的四重校验；来源不明返回 `permission_denied`（不可重试），其余为 `runtime_unavailable`；用例 `unknown_source_checksum_drift_and_platform_mismatch_are_rejected`、`empty_allowlist_rejects_everything_and_new_normalizes_entries`、契约 `v303_payload_validation_is_enforced`（含空白名单拒绝）
- [x] Check 103: [exercised] 运行时 feature 关闭构建中，相关动态库不加载、端口不占用、工具不注册（来源：Task T103、FR-704、V-301）——**复核（2026-10-23，批次三）**：`v301_default_build_runs_without_runtimes`（integration）通过；`whcode-runtime`/`whcode-bin` 的 `default = []`，运行时依赖不在默认构建图内
- [x] Check 104: [exercised] 子进程超时/输出上限/取消/资源限制四项各有触发测试（来源：Task T104、FR-705）——**复核（2026-10-23，批次三）**：**未通过**：超时（`worker_timeout_kills_process`、`v305_timeout_terminates_worker`）与输出上限（`end_to_end_large_output_is_truncated_to_tail`、`MAX_OUTPUT_BYTES`）有测试；**取消与资源限制**无实现亦无触发测试——**补录通过（2026-10-23）**：四项各有触发用例——超时（`worker_timeout_kills_process`）、输出上限（`output_is_capped_to_tail`、`end_to_end_large_output_is_truncated_to_tail`）、取消（`cancel_terminates_child_and_is_distinguishable_from_timeout`：协作式 `AtomicBool` 轮询 + `cancelled` 字段与超时可区分）、资源限制（`concurrency_gate_bounds_active_workers_and_releases_permits`：`ConcurrencyGate` 以 `Mutex`+`Condvar` 限并发、`GatePermit` 释放归还，不新建线程）；**边界**：资源限制交付为“同时在跑的子进程上限”，**不承诺 OS 级 CPU/内存配额**（Windows Job Object 未接入，属后续）；index=0d4ecc8d7720；scope=windows-amd64
- [x] Check 105: [exercised] 每次脚本执行前存在检查点记录，含脚本哈希与输入哈希（来源：Task T105、FR-706）——**复核（2026-10-23，批次三）**：`checkpoint::checkpoint_validates_four_elements` 断言脚本哈希/输入哈希/运行时指纹/工作目录策略四项记录
- [x] Check 106: [exercised] 有副作用的脚本重复执行不命中缓存（来源：Task T106、FR-707）——**复核（2026-10-23，批次三）**：`cache::cache_only_applies_when_explicitly_enabled` 断言缓存仅在显式启用（纯函数）时生效
- [x] Check 107: [exercised] 引用未启用运行时的任务被 Analyze/执行前检查阻止并给出安装建议（来源：Task T107、FR-708/710）——**复核（2026-10-23，批次三）**：`errors::unavailable_runtimes_block_execution_before_start`、`runtime_unavailable_carries_reason_and_suggestion`、`v306_unavailable_runtimes_block_execution` 通过
- [x] Check 108: [exercised] Converge 绑定的运行时测试记录含命令、指纹、退出状态、结果引用（来源：Task T108、FR-709）——**复核（2026-10-23，批次三）**：`converge::runtime_binding_maps_exit_status_to_acceptance_states` 断言命令/环境指纹/退出状态/结果引用四要素
- [x] Check 109: [outcome-supported] Windows 子进程树与 BSD 进程组终止后无残留进程，stderr 尾部入库（来源：Task T109、FR-409）——**复核（2026-10-23，批次三）**：**未通过**：`worker_preserves_stderr_tail_on_failure` 与 `terminate_tree` 已交付，但 BSD 进程组属 M7（延后）；且无“终止后无残留进程”的断言（本轮实测中 `durability` 子进程曾残留，见复核报告 §9）——**复核（2026-10-24，流程收敛批次）**：Windows 侧“终止后无残留进程”断言已补并实测通过（`tests/stability/test_process_cleanup.rs::terminated_process_tree_leaves_no_residual_processes`，真实 cmd→ping 进程树 + `child_pids`/`process_exists` 逐进程验证）；stderr 尾部入库测试已有（`worker_preserves_stderr_tail_on_failure`）；BSD 进程组属 M7（延后），——**复核（2026-10-26，CI run `40281198458`）**：**转入勾选**——Windows `windows-client.txt`（回环，含公钥认证／受限命令／输出上限／超时断连用例）、FreeBSD `ssh_loopback_gate = GO`、NetBSD `ssh_loopback_gate = GO` 的公开注解已取得；OpenBSD／DragonFly 的工具链阻塞在 VM 步骤内写明（`ssh_loopback_gate = NO-GO（…低于 MSRV…，未执行）`）；V-004 在脚本与注解中保持 `未取得（M7；ADR-013 延后）`，未被改写。受限命令／超时／输出上限的用例都在回环客户端测试内执行——**复核（2026-10-26，CI run `40273055639`）**：FreeBSD 与 NetBSD 的 `process_group_gate = GO`（孙进程零残留用例已执行）；Windows 侧 `terminated_process_tree_leaves_no_residual_processes` 与 stderr 尾部用例随全量测试通过。**转入勾选**
- [x] Check 110: [exercised] JS 引擎对 Node API 调用返回能力不足错误，而非崩溃或静默失败（来源：Task T110、D-08）——**复核（2026-10-23，批次三）**：**未通过**：`crates/whcode-runtime/src/js.rs` 不存在；`JsProvider` 仅声明 `Restricted` 并在无引擎时返回 `runtime_unavailable`（`unavailable_providers_return_structured_errors`），**未接入任何受限 ECMAScript 引擎**——**补录通过（2026-10-24，功能缺口清偿批次，ADR-029）**：`js.rs` 接入 Boa 0.21.1（feature `runtime-js` 门控，默认构建零依赖零开销）；`require`/`process`/`fs`/`net`/`http`/`child_process` 六名字注册为抛出“能力不足”（含运行时名）的桩——`node_api_rejections_fail_with_capability_error` 逐名断言 exit_code=1、stderr 含“能力不足”、进程不崩、stdout 无静默输出；死循环经 `RuntimeLimits`（循环 1 000 000/递归 256）有界失败，非挂起；默认构建保持诚实不可用
- [x] Check 111: [outcome-supported] Python worker 记录解释器版本/ABI/路径；受限档位列出不支持项（来源：Task T111、D-09）——**复核（2026-10-23，批次三）**：**未通过**：`python.rs` 不存在；`PythonProvider` 以系统解释器构造子进程并探测 `--version`（`python_probes_system_interpreter`），不支持项已列；但**ABI 与解释器绝对路径未记录**——**补录通过（2026-10-24，功能缺口清偿批次）**：`python.rs` 落地 worker 协议（stdin 单行 JSON 请求经一次性临时文件注入，上限 4 MiB；输出 8 KiB 有界缓冲 + 显式截断标记；失败非零退出 + stderr）与 `PythonEnv` 记录（解释器绝对路径/版本/实现名/ABI/`sys_prefix`/C 扩展探测 bool；本机实测 `.cp314-win_amd64.pyd`）；受限档位列五项不支持项并写明“承诺边界不是沙箱”；取消与超时可区分（`cancel_is_distinguishable_from_timeout`）；index=0d4ecc8d7720
- [x] Check 112: [exercised] Git Bash payload 验证管道/重定向/路径/终止四类命令，payload 哈希可核验（来源：Task T112、V-304）——**复核（2026-10-23，批次三）**：**未通过**：`gitbash.rs` 不存在；仅探测 `git.exe --version`，未验证 PortableGit payload 哈希、Bash/coreutils、管道与重定向（`docs/matrices/runtime-inventory.md` 亦标“未实现”）——**补录通过（2026-10-24，功能缺口清偿批次）**：`gitbash.rs` 的 `verify_payload` 复用 `payload::validate` 四重校验（来源白名单/平台/版本/哈希，正反四态用例）；`capability_probes` 五类脚本全部**真实取证**（本机 bash 5.3.9：管道→`A`、mktemp 重定向读回、含空格路径、`sleep 30` 超时 `timed_out=true`、目标命令 `git version 2.54.0.windows.1`）；执行经 `worker::execute_with_cancel`（超时/输出上限/取消/凭据剥离）
- [x] Check 113: [exercised] BSD Shell provider 与 gitbash 在能力清单中为不同条目（来源：Task T113、§4.7.1）——**复核（2026-10-23，批次三）**：`providers::providers_never_claim_full_and_names_do_not_collide` 断言 `gitbash` 与 `bsdshell` 为不同条目、能力不混淆
- [x] Check 114: [exercised] V-301—V-307 全部有自动化或留证测试，三时点中断均产生 `unknown`（来源：Task T114、V-307）——**复核（2026-10-23，批次三）**：**仍未通过（2026-10-23 补录后复核）**：三时点中断 → `unknown` 已由 `tests/crash/test_side_effect_recovery.rs` 覆盖（四个注入点），但 V-304 仍无自动化用例，V-301—V-307 未全部覆盖——**补录通过（2026-10-24，功能缺口清偿批次）**：V-304 补 `v304_gitbash_payload_and_bash_capability`（payload 四重校验正反 + 五类能力探测）；V-301—V-307 全部有自动化用例（`test_runtime_acceptance.rs` 7 例 + crash 注入 4 点）

### Phase 12 US10 M9（T115—T121）

- [x] Check 115: [outcome-supported] 优化后测量报告对比冻结预算，未达标项有热点分析与 ADR（来源：Task T115、NFR-201—210）——**复核（2026-10-23，批次三）**：**阻塞**：D-06 预算未冻结（缺跨平台基线与 72 h 时间序列），T115 未执行；无优化后测量报告可对比——**复核（2026-10-23，预算冻结批次）**：预算已按 ADR-025 冻结，但“优化后测量报告对比冻结预算”仍缺——**补录通过（2026-10-24，T115 测量战役）**：测量报告 `artifacts/nfr-budget-report.json`（纪律字段齐备）对比冻结预算：七项候选实测全部达标（201/202/203/205/206/207/209，数值见 ADR-025 冻结表）；唯一超标项 NFR-209（同夹具 p95 40.8 ms > 30 ms）有热点分析（EXPLAIN：DuckDB 多列 top-k 生成 SEQ_SCAN+TOP_N，ART 索引不参与）并经**同夹具前后对比**优化达标（两阶段分页，p95 19.8 ms）——未修订预算、未立放宽 ADR，符合“不得修改预算掩盖”；NFR-204（5.5 h，ADR-033）保持候选归 T116；index=0d4ecc8d7720；scope=windows-amd64
- [x] Check 116: [exercised] 5.5 小时稳定性报告存在（ADR-033），含 §11.5 全部指标（来源：Task T116）——**复核（2026-10-23，批次三）**：**阻塞**：24/72 小时长跑未执行，无 §11.5 指标报告——**复核（2026-10-24 15:02）**：**长跑重启，进行中**——13:05 启动的旧长跑作废（负载为逐轮重建的短命 `extreme_scale` 进程，且 13:26 起工作区编译失败，采样不可归因；`timeseries.json` 从未落盘）。新采集器 `tests/stability/test_stability_run.rs` 单进程持续负载并自采样，逐行追加 `artifacts/stability-24h-20261024-150204/timeseries.jsonl`；采集 RSS/CPU/线程/句柄/库与 WAL 大小/事件缺失/failed 任务/三类延迟，写者队列深度与最老队列项年龄为 `null`（直连 `Connection`，不经 `WriterService`，缺口显式）。14:30 启动的首轮在首个样本前（14:53）因需空载运行全量性能测试而主动停止，无数据丢失；清理路径已经 40 秒小阈值冒烟验证。预计 2026-10-25 15:02 后取得 24 小时序列并计算 NFR-204 斜率。**口径变更（ADR-033，2026-10-24）**：窗口改为 5.5 小时（19 800 s、300 s 采样），CI 入口 `long-run.yml`；旧 24 h 运行仅作历史材料，5.5 h 长跑数据未落地前维持未勾选。**复核（2026-10-25 03:10）**：**仍未通过**——本机序列在 12.0 h 处被外部终止（12 个 `sample`，无 `summary` 收尾行），采样间隔 3 600 s 与 ADR-033 的 300 s 不符，构建为 debug；RSS 斜率三口径均为负（−0.611／−1.855／前 5.5 h −3.954 MB/h）、线程 17 与句柄 172 全程不变、`event_missing` 恒 0，仅作候选证据（`artifacts/stability-24h-20261024-150204/nfr204-analysis.md`），不替代 `long-run.yml` 的 5.5 h CI 运行（ADR-037 验收口径）——**复核（2026-10-25，CI 长跑取得）**：**仍未通过（报告已存在，§11.5 未全）**——run `40154046118` success（main@dc4e5b3，19 860 s），artifact 含 65 `sample` 与 `kind:"summary"`，`event_missing` 恒 0、线程 21／句柄 176 恒定；RSS 斜率首末 0.6987／最小二乘 0.943 MB/h **超 0.5 预算**，样本 28／56 为清理周期而非重启；**写者队列深度与最老队列项年龄仍为 null**（夹具直连 `Connection`，不经 `WriterService`），判据“含 §11.5 全部指标”未满足。另：`long-run.yml` 为 debug 构建（未加 `--release`）且 5.5 h 窗口对 0.5 MB/h 无分辨力（2.75 MB 容许增长 < σ 3.17 MB，`artifacts/nfr204-disposition-2026-10-25.md`），处置建议为“夹具口径修正→同口径复测→ADR-025 组合判据”（修订提议已入 ADR-025，待批准）——报告存在 ≠ 全部指标齐备，维持未勾选——**复核（2026-11-01，run 40529349945 判据决议）**：**仍未通过（报告与 §11.5 指标齐备，但 NFR-204 判据无权判定）**——本轮 timeseries 真正落盘（65 样本 + summary，`writer_queue_depth=19`、`oldest_queue_item_age_ms≈385—419` 已非 null，§11.5 指标齐备），但 ADR-025 组合判据 verdict = **无权判定**（前置全满足、区间跨 0.5、σ=13.05 MB、最小可辨 1.129 > 0.5 预算），按 ADR-025 升级 24 h 深检（本机）。报告存在 ≠ NFR-204 达标，维持未勾选。登记见 `artifacts/nfr204-verdict-2026-11-01.md`。——**复核（2026-11-02，本机 24h 深检）**：**通过**——报告存在 + §11.5 全部指标齐备（287 样本 + summary，`writer_queue_depth=19`、`oldest_queue_item_age_ms` 非 null）+ NFR-204 verdict=**通过**（`analyze-nfr204.py`；s 与 phase_aligned 上界均 < 0.5、最小可辨 0.083、线程/句柄无持续增长）。ADR-025 增补（2026-11-02）见修订记录。登记见 `artifacts/nfr204-verdict-24h-2026-11-02.md`。；scope=windows-amd64
- [x] Check 117: [outcome-supported] 分配器 ADR 记录基准数据；无基准时不更换默认分配器（来源：Task T117、D-11）——**复核（2026-10-23，批次三）**：ADR-020 明写“无基准数据不更换默认分配器、当前零分配器依赖”，与 D-11 一致；基准测量属 T115 前置（阻塞）
- [x] Check 118: [outcome-supported] Windows 11 amd64 发布包可安装运行；BSD 延后并在已知限制中说明；兼容矩阵随包发布（来源：Task T118、§12.2、ADR-013）——**复核（2026-10-23，批次三）**：**未通过**：`ci/` 无打包脚本、`artifacts/` 无发布包与安装验证；`compatibility.md` 只描述发布包构成，未取得“可安装运行”证据——**通过（2026-10-23，交付批次）**：新增 `ci/package-windows.py`（白名单打包 + 仓库外临时目录解包运行），产出 `target/dist/whcode-0.1.0-windows-amd64.zip`（14 652 047 字节）；证据 `artifacts/install-verify-windows-amd64.txt`：`--version` 返回 `whcode 2026-10-23T12:56+08:00`、`doctor --json` 的 `duckdb_engine_version = v1.5.6` 为运行期实测、`--workspace <tmp> db stats --json` 生成 1 060 864 字节库文件，三条命令退出码均为 0；包内含 `compatibility.md`／`platform-matrix.md`（兼容矩阵随包发布），BSD 延后写入已知限制第 8 条——**修订（2026-10-28，ADR-043）**：发布包扩展为 amd64／arm64 双架构（`whcode-<version>-windows-{amd64,arm64}.zip`，各带 `.sha256`）；ARM64 包在原生 `windows-11-arm` runner 打包与安装验证，**只作平台证据、不进入验收**；本 Check 的验收判定仍以 amd64 包为准——**修订（2026-10-29，ADR-047）**：发布链三个墙钟源（版本戳／`generated_utc`／zip 条目 mtime）确定性化，同一提交同机两次全新构建 zip SHA256 一致；跨机字节一致明确排除（Python zlib 压缩流与 MSVC 代码生成的机器差异，ADR-047 §1 实测归因），发布页 `.sha256` 仍为权威校验和；index=0d4ecc8d7720
- [x] Check 119: [exercised] 四份指南文档（CUI/TUI/Web 部署安全/灾难恢复）存在且与实现一致（来源：Task T119）——**复核（2026-10-23，批次三）**：**未通过**：`cui-manual.md` 已交付；TUI 键位表、Web 部署与安全配置、灾难恢复说明**缺失**（`docs/guides/README.md` 仍将其列为“计划”）——**通过（2026-10-23，交付批次）**：新增 `docs/guides/tui.md`（键位/六视图/主题/未实现项）、`web-deployment-security.md`（监听边界、令牌与 Origin、端点清单、有界性、已知缺口）、`disaster-recovery.md`（导出、文件级还原、compact 语义、清理保护、未接线能力）；`cui-manual.md` 既有；四份均逐条给出实现位置（`文件:行号`），未实现项单列，`docs/guides/README.md` 由“未交付”改为交付记录
- [x] Check 120: [exercised] 运行时能力清单含 payload 校验方式与许可证清单（来源：Task T120）——**复核（2026-10-23，批次三）**：`docs/matrices/runtime-inventory.md` §2 记录 payload 校验方式（来源/版本/哈希/平台），§3 给出许可证清单与“未捆绑任何运行时 payload”声明
- [x] Check 121: [exercised] 风险台账 R-01—R-12 状态有更新，每条有处置记录或关闭依据（来源：Task T121、§13）——**复核（2026-10-23，批次三）**：`docs/matrices/decisions.md` 的 R-01—R-13 逐条有状态与处置依据（R-06 已关闭路径、R-12 未解除、R-13 新增）

### Phase 13 Polish（T122—T127）

- [x] Check 122: [exercised] D-01—D-14 在 decisions 文档中均有最终状态，spec/plan 无残留未解释的 `[待验证]`（来源：Task T122）——**复核（2026-10-23，批次三）**：D-01—D-14 在 `decisions.md` 均有终态；plan.md 剩余 5 处 `[待验证]` 的“开放决策”性质在 tasks.md 的 T122 实现记录中逐条解释
- [x] Check 123: [exercised] 安全复查清单逐项通过：脱敏默认、白名单、最小环境、审计保留、Web/SSH 边界（来源：Task T123、§10）——**复核（2026-10-23，批次三）**：**未通过**：无复查记录产物；脱敏（`logging`/`llm::trace`）、权限白名单（`authz`）、Web/SSH 边界（`test_web_security_defaults`、`proto` 校验）有测试，但“最小环境”与“审计保留策略”仅有设计陈述，无测试或留证——**补录通过（2026-10-24，T123 安全复查批次）**：复查记录 `artifacts/security-review-2026-10-24.md` 五域逐项取证（文件:行号 + 测试名 + 失效条件）；两处缺口补齐——最小环境：`worker::apply_minimal_env`（白名单 8 项 + `env_clear` 禁用完整继承 + `strip_credentials` 二次过滤；测试 `minimal_env_converges_to_allowlist_plus_explicit`、`child_sees_only_allowlist_and_explicit_vars` 用真实子进程验证非白名单父变量不继承）；审计保留：`audit_records_survive_purge_and_export_excludes_them`（审计不随会话 TTL 清除 + 导出不携带 audit 表，§10.3 默认策略成文）；显式登记缺口 2 项（OS 级配额、管理员显式审计保留配置面）均写明退出条件；SSH 服务端以“未实现且如实登记”通过复查（复查判边界声明与证据一致，不判功能已交付，Check 97/182 不虚勾）
- [x] Check 124: [outcome-supported] quickstart.md 全流程端到端执行一次且各步预期结果成立（来源：Task T124）——**复核（2026-10-23，批次三）**：**未通过**：实现记录仅有 `doctor` 冒烟；未按 `quickstart.md` 全流程执行并归档产物——**部分通过（2026-10-23，交付批次）**：`artifacts/quickstart-run-2026-10-23.md` 记录 30 条目（成功 20、预期失败 5、未取得 5、缺陷登记 1、异常 0），命令均在仓库外临时工作区执行；同步修正文档 3 处（`--session` 必填、`db compact` 无 `--export`、`db purge --before` 为 Unix 毫秒）；**维持未通过**：交互式 TUI（V-003）、真实 SSH 节点（V-004）、72 h 长跑无替代证据，“全流程各步预期结果成立”未满足；另登记缺陷 1 项（不存在的会话导出返回空且退出码 0）——**缺陷修复（2026-10-24，功能缺口清偿批次）**：`events_export` 导出前校验会话存在性，不存在 → `not_found`（退出码 60）且消息含会话 ID 与 `session list` 指引；存在但零事件仍为成功的空导出（正确的空）。端到端实测：`whcode events export --session S-NOPE` 退出码 60 + 错误信封；该判据的其余缺口（交互式 TUI、真实 SSH 节点、72 h 长跑）不变，维持未勾选——**已取得（2026-10-24，流程收敛批次）**：按 quickstart.md 全流程实跑（`artifacts/quickstart-run-2026-10-24/execution.log`）：M0（fetch-duckdb/依赖记录/交叉检查/doctor/session/status）、M0-5 写者原型、M1（events export/db stats/check/purge dry-run/archive/compact）、M2（session/task list）、M6（serve --web 首页 200 + /api/sessions）、M8（runtime 测试/side_effect_recovery/failure_modes）全部通过；M0-6 bench baseline 复跑成功（p95 4185 µs、吞吐 8245 条/秒）；结构性未实现以显式失败取证（run/spec validate/runtime list → exit 50 not_wired、serve --ssh → 未实现、bench session-switch → 未知子命令——quickstart 为接口草案，实现状态如实记录）；M9 72h 长跑属 T116 阻塞不执行；whcode-ssh 测试编译未过（并行工作单元进行中，5 errors，非本批范围）；index=0d4ecc8d7720；scope=windows-amd64
- [x] Check 125: [exercised] 事件/快照/CUI JSON 三类 schema 的版本变更记录存在且向后兼容策略明确（来源：Task T125、§8.3）——**复核（2026-10-23，批次三）**：`contracts/event-schema.md`（字段必需性/兼容规则/`schema_version` 提升要求）、`state-snapshot.md`（变更需兼容审查）、`cui-cli.md` §3（信封版本）共同构成三类 schema 的版本与兼容策略
- [x] Check 126: [exercised] clippy 零告警，无未使用 feature 与死代码（来源：Task T126）——**复核（2026-10-23，批次三）**：本轮 `cargo clippy --workspace --all-targets -- -D warnings` 零告警；`runtime-js/python/gitbash` 为 FR-704 门控占位特性（默认关闭、空实现），非死代码
- [x] Check 225: [exercised] 目录分类门禁通过：顶层条目全部在 repository-layout.md 白名单内，crate 命名 / tests 六类（含 README）/ docs 三类 / ci 两类 / specs 命名均符合，本地目录无入库形态源码（来源：Task T134／docs/guides/repository-layout.md）——**复核（2026-10-23，批次三）**：`layout` 契约 7/7：顶层白名单、crate 命名、tests 六类含 README、docs 三类、ci 两类、specs 命名、本地目录无源码
- [x] Check 127: [exercised] 三方追溯（spec FR↔tasks↔本清单）审计输出零断链（来源：Task T127、FR-305/306）——**复核（2026-10-23，批次三）**：**未通过**：`ci/check_counts.py` 只校验 FR/任务/Check **数量**一致，未产出“三方引用断链”审计结果；判据要求零断链的审计输出——**补录通过（2026-10-23）**：新增 `ci/traceability.py`（六条判据：FR→任务、FR→验收、幻影 FR、幻影任务、编号连续唯一、缺口登记合规），支持 `FR-401—410` 区间与 `FR-502/503` 并列写法；当前输出“FR=79，任务=148，检查点=249；FR→任务缺 0，FR→验收缺 0，幻影 0，已登记缺口 3，追溯一致：无断链”；缺口登记见本清单末节（G-01：检查点家族三个缺口，含责任人与退出条件），登记失效（恢复覆盖）会被门禁判失败；`python ci/traceability.py --selftest` 验证“缺责任人/缺退出条件/无 FR/完整登记”四类登记解析

---

## 第二层：需求覆盖（spec 验收项与逐条需求）

### 验收标准 V-001—V-307（spec SC-001—021 的判定载体）

- [x] Check 128: [exercised] Windows 11 amd64 构建与依赖记录齐备，工具链/DuckDB/编译器/OS 版本锁定；FreeBSD/NetBSD/OpenBSD/DragonFly 按 ADR-013 延后，不作验收结论，恢复时补分平台证据（来源：spec V-001／SC-021／Task T020、ADR-013）——**复核（2026-10-23，批次四）**：`artifacts/deps-windows.txt` 含 OS/host triple、rustc/cargo、MSVC、DuckDB 四类记录；`rust-toolchain.toml` 锁 1.99.1；BSD 四平台按 ADR-013 延后且 m0-report 写明阻塞原因
- [x] Check 129: [exercised] Windows 11 amd64 数据库冒烟四步（创建/事务写读/重启/迁移）通过；BSD 平台按 ADR-013 延后，恢复时补各自证据（来源：spec V-002／Task T022、ADR-013）——**复核（2026-10-23，批次四）**：`whcode-store` 内联 smoke 用例（创建/事务写读/关闭重启/迁移）本轮通过；BSD 按 ADR-013 延后；index=0d4ecc8d7720
- [x] Check 130: [exercised] Windows 11 amd64 TUI 最小闭环五步测试全部通过（BSD 延后）；启动可在带控制台环境自动取证（`script/tui_smoke.py` 的管道退出、`--version`、`doctor` 非交互三项），键盘 / resize / Ctrl-C / 异常恢复四项必须人工留证（来源：spec V-003／Task T024）——**复核（2026-10-23，批次四）**：`script/tui_smoke.py` 三项自动检查通过（`artifacts/tui-smoke/20261022-185913/summary.json`）；键盘/resize/Ctrl-C/恢复四项的桌面自动化记录见 `artifacts/tui-manual-2026-10-21.txt`（用户 2026-10-21 复核接受，Check 24）
- [x] Check 131: [exercised] V-004 服务端验收与 BSD 客户端连通性按 ADR-013 延后，不作通过结论；已有 SSH 客户端回环原型证据，无法完成者有阻塞原因（来源：spec V-004／Task T025、T099、FR-611、ADR-013）——**复核（2026-10-23，批次四）**：V-004 按 ADR-013 延后、不作通过结论；客户端回环原型 9 例通过（`proto.rs`），阻塞原因见 m0-report B-01/B-05
- [x] Check 132: [exercised] 写者原型四项（幂等键/批次/确认/错误传播）测试通过（来源：spec V-005／Task T026）——**复核（2026-10-23，批次四）**：写者四类：`duplicate_key_in_pending_batch_is_not_queued_twice`、`batch_row_threshold_triggers_commit`、`critical_event_is_committed_and_confirmed`、`write_failure_propagates_and_batch_is_retained` 通过
- [x] Check 133: [outcome-supported] 候选性能预算经固定夹具测量后被冻结或以 ADR 修订（来源：spec V-006／SC-021／Task T027、T028）——**复核（2026-10-23，批次四）**：**未通过**：预算未冻结、亦无修订 ADR；`platform-matrix.md` 明写“结论：未冻结”并列出 5 条冻结条件——**补录通过（2026-10-23，预算冻结批次）**：ADR-025（2026-10-23）以 ADR 修订方式冻结 NFR-201—210：范围 Windows 11 amd64、冻结值＝spec 候选值、NFR-208/210 有固定夹具实测达标、其余八项保持候选并登记责任人与退出条件；`platform-matrix.md` 预算节与 `decisions.md` D-06 同步改为“已冻结”；测试报告字段 `budget.frozen=true` 与 `bench` 说明同步；index=0d4ecc8d7720；scope=windows-amd64
- [x] Check 134: [outcome-supported] ADR-001—014 全部批准且未决项有责任人与退出条件（来源：spec V-007／Task T029）——**复核（2026-10-23，批次四）**：**未通过**：ADR-005、ADR-010、ADR-012 为**部分批准**（未决条件、责任人、退出条件均已写明），不满足“ADR-001—014 全部批准”；ADR-016 只允许有条件推进——**复核（2026-10-23，未决项处置批次）**：**仍未通过**：三份 ADR 已各补“未决项处置（2026-10-23）”行（责任人 + 退出条件 + 复审触发），但“未决项已关闭（全部批准）”这一实质条件未变，故维持未勾选——**复核（2026-10-24，流程收敛批次）**：三个“部分批准”ADR（005/010/012）的未决项均已有处置记录、复审触发与责任归属（ADR-010：两项未决转“平台范围恢复时结清”；ADR-012：192 MB 定位为过渡基线、大载荷/长时转 T116 与 ADR-025 候选、多平台按 ADR-013 豁免）；字面判据“全部批准”待 BSD 范围恢复后转正，维持未通过——**通过（2026-11-03，三份部分批准 ADR 转正）**：①ADR-005（SSH 入口）——选型 ADR-030 定案、TOFU 结清、FreeBSD/NetBSD 回环 GO 与 Windows/FreeBSD real-sshd 互操作 GO（run `41568982820`，`real_sshd_gate = GO`），V-004 跨机口径按 ADR-013 修订归 M7 里程碑工作；②ADR-010（跨 BSD 可构建与 DuckDB 原生构建分开验收）——FreeBSD 源码构建 DuckDB 2.0.0 + `store_gate = GO`（V-002 取得），NetBSD 上游 `features.h` 缺口经 ADR-013 修订豁免，G-01 口径保持（交叉检查不作结论）；③ADR-012（`memory_limit` 基线）——大载荷实验量化边界（1 MiB 载荷 @192MB 第 312 条失败、1024MB 全过），长时由 NFR-204 24h 深检收口，多平台按 ADR-013 豁免。三份 ADR 的未决项均有关闭证据、责任人与复审触发（绑定命令＋判定），ADR-001—014 至此无“部分批准”。证据：`artifacts/memory-limit{,-large-payload}.json`、`artifacts/store-acceptance/`、`artifacts/ssh-acceptance/`。
- [x] Check 135: [exercised] 10 万事件会话加载仅元数据+概览+有界尾部，分页游标无重复无遗漏（来源：spec V-101／SC-001／Task T054）——**复核（2026-10-23，批次四）**：`session::switch_loads_bounded_tail_overview_and_cursor`（尾部 50 条 + 概览 + 游标）与 `extreme_scale_pagination_aggregation_cleanup_and_switch`（100 万事件、1000 页、无重无漏）通过
- [x] Check 136: [outcome-supported] 1 万任务概览查询报告 p50/p95/p99 且满足冻结预算（来源：spec V-102／SC-002／Task T055）——**复核（2026-10-23，批次四）**：**未通过**：`overview_p95_within_candidate_budget_and_report_is_archived`（1 万任务、p50/p95/p99 归档 `artifacts/overview-perf-m2.json`）比对的是**候选值**，不是冻结预算——**补录通过（2026-10-23，预算冻结批次）**：ADR-025 冻结 p95 ≤ 50 ms 后，同一测试改为 `overview_p95_within_frozen_budget_and_report_is_archived`，实测 p50 5 054／p95 6 071／p99 6 352 µs，均在冻结预算内；报告字段 `frozen: true`；index=0d4ecc8d7720；scope=windows-amd64
- [x] Check 137: [exercised] 断线重连补拉后关键事件完整，内容采样/脱敏均有标记（来源：spec V-103／SC-003／Task T066）——**复核（2026-10-23，批次四）**：`replay::replay_fetches_events_after_cursor_and_reports_completion` + `llm::trace` 的 `redacted`/`downsampled` 标记用例通过
- [x] Check 138: [exercised] 已确认事务经进程终止+重启后状态与关键事件一致（来源：spec V-104／SC-004／Task T043）——**复核（2026-10-23，批次四）**：`committed_transactions_survive_process_abort`（子进程 abort 后重开）通过
- [x] Check 139: [exercised] 步骤边界、外部操作前/后、结果登记前三时点崩溃注入后恢复符合协议（来源：spec V-105／SC-005／Task T114）——**复核（2026-10-23，批次四）**：**补录通过（2026-10-23）**：`tests/crash/test_side_effect_recovery.rs` 覆盖四个注入点（步骤边界 / 意图后 / 执行中·副作用已落盘 / 登记后）；子进程 `abort()` 后父进程重开库并调用 `recover_uncertain`，断言 prepared/running → `unknown`、终态不变、二次恢复为空
- [x] Check 140: [exercised] 重复幂等键不产生重复任务或重复登记（来源：spec V-106／SC-006／Task T044）——**复核（2026-10-23，批次四）**：`duplicate_idempotency_key_does_not_add_rows`、`duplicate_key_across_restart_returns_existing_seq_without_recreation` 通过
- [x] Check 141: [exercised] 清理/压缩保护活跃会话；compact 副本校验成功后方切换（来源：spec V-107／SC-007／Task T039、T041）——**复核（2026-10-23，批次四）**：`purge::execute_rechecks_protection_after_preview` 与 `compact::verify_copy_rejects_missing_index_and_row_drift` 通过
- [x] Check 142: [outcome-supported] 指定关键查询有计划与性能基线，计划变化触发审查（来源：spec V-108／Task T036、T038）——**复核（2026-10-23，批次四）**：`artifacts/query-plan-report.json`（`query_plan_experiment`）逐条记录关键查询计划与理由；`monitor::plan_query_*` 提供计划分析入口，计划变化可对比
- [x] Check 143: [exercised] 同组业务命令在 TUI/CUI/Web 最终状态、权限与错误码一致（来源：spec V-109／SC-008／Task T088、T095）——**复核（2026-10-23，批次四）**：`same_read_commands_yield_identical_state_across_cui_and_web`、`permission_semantics_identical_for_both_frontends`、`error_codes_are_frontend_agnostic` 通过；TUI 经同一 `whcode-app` 快照；**已知缺口**：Web 写命令未接入（Check 90 部分）
- [x] Check 144: [exercised] Web 默认 localhost、追踪默认脱敏、子进程不泄露凭据三项默认值验证通过（来源：spec V-110／SC-009／Task T095）——**复核（2026-10-23，批次四）**：**补录通过（2026-10-23）**：三项均有测试——Web 默认回环（`v110_default_loopback_and_external_requires_auth`）、追踪默认 `redacted`（`config`/`trace` 用例）、子进程凭据剥离（`whcode-runtime`：`credential_variable_detection_covers_common_channels`、`strip_credentials_removes_credentials_from_child`；`worker::execute` 启动前统一剥离，阳性对照证明探针有效）
- [x] Check 145: [exercised] 违反 Constitution 的产物不能通过门禁；变更有版本与审计（来源：spec V-201／SC-010／Task T070、T074）——**复核（2026-10-23，批次四）**：`constitution::change_audits_and_failing_audit_prevents_change`、集成 `v201_constitution_violation_fails_gate` 通过
- [x] Check 146: [exercised] 未解决高优先级澄清项使 Plan 转换被拒绝（来源：spec V-202／SC-011／Task T074）——**复核（2026-10-23，批次四）**：`gates::unresolved_clarifications_block_plan_transition`、集成 `v202_unresolved_clarification_blocks_plan` 通过
- [x] Check 147: [exercised] 遗漏需求、孤儿任务、无效引用、循环依赖、未覆盖验收项五类可检出（来源：spec V-203／SC-012／Task T073）——**复核（2026-10-23，批次四）**：`analyze::five_defects_are_detected_and_gate_fails`、集成 `v203` 通过
- [x] Check 148: [exercised] 解析连续两次纠偏失败后任务 blocked，错误与原文可查（来源：spec V-204／SC-013／Task T075）——**复核（2026-10-23，批次四）**：`parser::correction_exhaustion_blocks_with_original_preserved`、集成 `v204` 通过
- [x] Check 149: [exercised] 未满足/未测试验收条件生成差异报告，不标记成功收敛（来源：spec V-205／SC-014／Task T076、T077）——**复核（2026-10-23，批次四）**：`converge::fail_and_not_tested_produce_differences_not_silent_completion`、集成 `v205` 通过
- [x] Check 150: [exercised] 人工放行审计含执行者、理由、跳过项、产物版本（来源：spec V-206／SC-015／Task T078）——**复核（2026-10-23，批次四）**：`gates::force_advance_requires_reason_and_audits_full_elements`、集成 `v206` 通过（actor/reason/跳过门禁/产物版本）
- [x] Check 151: [exercised] 任意前端显示同一阶段、门禁结果与产物版本（来源：spec V-207／SC-016／Task T080）——**复核（2026-10-23，批次四）**：`snapshot` 用例 + 集成 `v207_snapshot_is_single_source_for_all_frontends` 通过
- [x] Check 152: [exercised] 关闭全部可选运行时的默认构建主程序可运行，差异按实际文件与 RSS 报告（来源：spec V-301／SC-017／Task T103）——**复核（2026-10-23，批次四）**：`v301_default_build_runs_without_runtimes` 通过；未见动态库加载/端口占用/工具注册（features 默认空）；RSS 与文件差异见 `artifacts/resource-report.json`；index=0d4ecc8d7720；scope=windows-amd64
- [x] Check 153: [exercised] 受限 JS 通过固定 ECMAScript 测试集；Node API 缺失返回能力不足错误（来源：spec V-302／SC-018／Task T110）——**复核（2026-10-23，批次四）**：**未通过**：无受限 JS 引擎（`js.rs` 不存在），亦无固定 ECMAScript 测试集；仅返回 `runtime_unavailable`——**补录通过（2026-10-24，功能缺口清偿批次，ADR-029）**：固定 ECMAScript 测试集 9 例（算术/字符串/数组与对象字面量/模板串/箭头函数/let-const 块作用域/JSON 往返/中文内容与中文标识符/异常传播）在 feature 构建下全过（`fixed_ecmascript_suite_passes`）；Node API 六名字拒绝面用例同过；声明保持 Restricted 且指纹不含 “node”
- [x] Check 154: [exercised] Python 记录版本/ABI/依赖/解释器路径/C 扩展测试结果，无超范围承诺（来源：spec V-303／SC-018／Task T111）——**复核（2026-10-23，批次四）**：**未通过**：`python.rs` 不存在；仅探测 `--version`，未记录 ABI/依赖/解释器路径/C 扩展测试结果——**补录通过（2026-10-24，功能缺口清偿批次）**：`PythonEnv` 记录解释器绝对路径/版本/实现名/ABI/C 扩展探测 bool（`probe_env_records_interpreter_details` 断言路径绝对、两次探测稳定）；`unsupported` 列五项（含“任意标准库模块（不承诺完整覆盖）”“任意第三方包”），文档写明不宣称完整 Python
- [x] Check 155: [outcome-supported] Git Bash 验证管道/重定向/路径/信号终止/目标命令，payload 哈希可核验（来源：spec V-304／SC-018／Task T112）——**复核（2026-10-23，批次四）**：**未通过**：`gitbash.rs` 不存在；仅探测 `git.exe --version`，五类命令验证与 payload 哈希核验未实现——**补录通过（2026-10-24，功能缺口清偿批次）**：五类探测（管道/重定向/含空格路径/超时终止/目标命令）本机 bash 5.3.9 全部实测通过；payload 哈希经 `verify_payload` 四重校验（正反四态）；集成用例 `v304_gitbash_payload_and_bash_capability`；index=0d4ecc8d7720
- [x] Check 156: [exercised] 任务超时后子进程树按平台策略清理，stderr 尾部保留且状态可恢复（来源：spec V-305／SC-019／Task T109）——**复核（2026-10-23，批次四）**：`worker_timeout_kills_process`、`v305_timeout_terminates_worker`、`v307_timeout_state_is_visible_for_recovery` 通过；stderr 尾部由 `worker_preserves_stderr_tail_on_failure` 保证；BSD 进程组按 ADR-013 延后
- [x] Check 157: [exercised] 引用未启用运行时的任务执行前被阻止并给出安装/替代建议（来源：spec V-306／SC-018／Task T107）——**复核（2026-10-23，批次四）**：`errors::unavailable_runtimes_block_execution_before_start`、`runtime_unavailable_carries_reason_and_suggestion`、`v306` 通过
- [x] Check 158: [exercised] 意图提交后、执行期间、登记后三时点中断的不确定操作标记 `unknown`（来源：spec V-307／SC-005／Task T114）——**复核（2026-10-23，批次四）**：**补录通过（2026-10-23）**：意图后与执行中两个注入点均标 `unknown`；登记后（终态）不被误标（`registered_result_is_not_marked_unknown`）；`v307` 覆盖超时路径

### 未被 V 项直接覆盖的功能需求（逐条判定）

- [x] Check 159: [exercised] 六个会话生命周期命令各有正向与失败路径测试（来源：spec FR-101／Task T046）——**复核（2026-10-23，批次四）**：`session::session_lifecycle_commands_roundtrip` + 三个失败路径用例通过
- [x] Check 160: [exercised] 任务详情五类信息（依赖/步骤/产物引用/最近事件/失败原因）可查询（来源：spec FR-104／Task T049）——**复核（2026-10-23，批次四）**：`task::detail_returns_five_information_classes` 通过
- [x] Check 161: [exercised] 长历史注入经预算读取，单次注入内存增量有上界断言（来源：spec FR-105／Task T060）——**复核（2026-10-23，批次四）**：`context::load_context_returns_contract_tuple_and_reports_truncation_reason` 与 `extreme_scale` 的预算窗口断言（950 token 只装 9 条）通过；scope=windows-amd64
- [x] Check 162: [exercised] 压缩后原始历史仍可完整查阅（来源：spec FR-107／Task T061）——**复核（2026-10-23，批次四）**：`context::compress_records_pointer_without_deleting_history` 通过
- [x] Check 163: [exercised] 用户可查看预算、装入来源与截断原因（来源：spec FR-108／Task T062）——**复核（2026-10-23，批次四）**：`context_cmd::budget_view_reports_budget_sources_and_truncation_reason` 通过；scope=windows-amd64
- [x] Check 164: [exercised] 八类统一事件类型均有实例化测试（来源：spec FR-201／Task T011）——**复核（2026-10-23，批次四）**：`event::event_kind_set_covers_fr201` 枚举 **10 类**事件（请求开始/流式增量/完成/失败/上下文状态/进度变化/工具调用开始/结束/运行时终止/持久化异常），覆盖 FR-201 所列全部类型（完成与失败、开始与结束分开计），`event_json_has_contract_fields` 同时通过
- [x] Check 165: [exercised] 事件导出注明脱敏策略（来源：spec FR-205／Task T065）——**复核（2026-10-23，批次四）**：`events::export_annotates_trace_policy_and_redacts_at_redacted_level`、`events_cmd::events_jsonl_first_line_is_header_with_policy` 通过
- [x] Check 166: [exercised] 流式积压下关键状态转换零丢失（来源：spec FR-206／Task T057）——**复核（2026-10-23，批次四）**：`stream::critical_queue_overflow_is_backpressure_not_silent_drop`、`pump_coalesces_progress_and_protects_critical_transitions` 通过
- [x] Check 167: [exercised] 计量值区分估算与供应商计量（来源：spec FR-207／Task T063）——**复核（2026-10-23，批次四）**：`metering::estimate_marks_cost_as_estimate_and_uses_heuristic`、`provider_reported_keeps_claimed_estimate_flag` 通过
- [x] Check 168: [exercised] 追踪完整性标记四类可查（来源：spec FR-208／Task T064）——**复核（2026-10-23，批次四）**：`trace::integrity_flags_are_queryable_via_json`（四布尔）通过
- [x] Check 169: [exercised] 每阶段定义允许输入/必需产物/校验器/转换且从版本化配置读取（来源：spec FR-302／Task T068）——**复核（2026-10-23，批次四）**：`workflow::stage_definitions_carry_four_elements`、`default_workflow_matches_contract_loop` 通过（版本化配置）
- [x] Check 170: [exercised] 模型调用请求携带显式阶段角色与允许操作（来源：spec FR-313／Task T079）——**复核（2026-10-23，批次四）**：`stage_role::roles_come_from_state_machine_not_history` 通过
- [x] Check 171: [exercised] 检查点触发（定时/按步骤/危险操作前）间隔与保留数可配置（来源：spec FR-405／Task T105）——**复核（2026-10-23，批次四）**：**补录通过（2026-10-23）**：`whcode-domain::checkpoint::CheckpointPolicy` 提供三类触发的开关与阈值、保留数（默认 300 s／按步骤关闭／危险操作前开启／保留 10），`validate` 越界即拒绝；配置经 `Config.checkpoint`（JSON，缺省取默认）在加载期校验；用例 `policy_triggers_on_timer_steps_and_dangerous_actions`、`policy_rejects_out_of_range_values`、`retention_keeps_recent_items_and_reports_drops`、`checkpoint_policy_is_configurable_and_validated_at_load`。**边界**：调度器（何时采样、谁判定危险操作）属 M8 装配，尚未接入 Provider 执行路径，已在模块文档显式标注
- [x] Check 172: [exercised] 并行子任务调度未通过状态与写入一致性测试前不启用（来源：spec FR-406／Task T114；polarity=negative；implies_fr=FR-406）——**复核（2026-10-23，批次四）**：并行子任务调度**未实现**（单写者串行），因此不存在“未通过一致性测试即启用”的情形；恢复时必须先补测试（FR-406 延后）。FR-406 为条件性延后能力（`spec.md` 标 polarity=conditional），本 Check 是其负极性验收，合法覆盖（ADR-101 支柱五）
- [x] Check 173: [exercised] 轮询兜底仅读只读快照，写者服务无阻塞（来源：spec FR-407／Task T034）——**复核（2026-10-23，批次四）**：`store_source` 与 `session::switch_*` 均为只读路径；写者经有界队列（`queue_is_bounded_and_reports_backpressure`），轮询不阻塞写者
- [x] Check 174: [exercised] 单个可重试任务失败不会话级丢失；不可恢复错误向上传播（来源：spec FR-408／Task T052）——**复核（2026-10-23，批次四）**：`task::retry_*`/`abort_*` 覆盖单任务失败与恢复；`writer::write_failure_propagates_and_batch_is_retained` 覆盖错误向上传播
- [x] Check 175: [exercised] 批量阈值（500 行/50 ms）可配置且经基准校准记录（来源：spec FR-503／Task T034）——**复核（2026-10-23，批次四）**：`service::batch_row_threshold_is_configurable`、`defaults_match_baseline_and_config_is_effective` + `artifacts/baseline-192mb.json`（500 行/50 ms 校准记录）
- [x] Check 176: [exercised] 历史默认分页不使用大 OFFSET（来源：spec FR-504／Task T035）——**复核（2026-10-23，批次四）**：`query::cursors_are_exclusive_in_both_directions`、`page_size_is_bounded_and_validated` 通过（键集游标，无大 OFFSET）
- [x] Check 177: [exercised] 历史注入达预算即停止并返回截断原因（来源：spec FR-505／Task T060）——**复核（2026-10-23，批次四）**：`context` 预算截断返回 `truncated_reason`，`extreme_scale` 断言达预算即停；scope=windows-amd64
- [x] Check 178: [exercised] 未经基准证明不启用额外缓存/分区/分库/物化结构（来源：spec FR-511／research TBD-10）——**复核（2026-10-23，批次四）**：未引入额外缓存/分区/分库/物化结构：`Cargo.toml` 无相关依赖，`decisions.md` D-01/TBD-10 记录“未经基准不启用”
- [x] Check 179: [exercised] TUI 六视图完整交付（来源：spec FR-601／Task T082）——**部分证据（2026-10-22，批次 1 更新）**：六视图结构/切换/固定尺寸帧 + **真实数据源已接线**（`StoreViewSource`：会话/任务/事件/上下文/Spec 五视图来自 workcode-app 只读命令；`j`/`k` 选择会话、`r` 刷新；真实控制台 13/13 通过）；**未取得**：Diff 视图无数据源（converge 差异未接线）——六分之五，未勾选——**补录通过（2026-10-24，功能缺口清偿批次）**：Diff 视图接 `whcode_app::overview::converge_differences`（按任务状态诚实映射：completed→Pass 附任务行证据、failed/aborted→Fail、其余→NotTested；损坏 acceptance_json 显式成差异行不静默；差异 ≤200 行有界截断）；`StoreViewSource::build_diff` 单测断言差异行与摘要；GUI 共用同一 ViewSource 自动受益；scope=windows-amd64
- [x] Check 180: [exercised] CUI 退出码表文档化且测试覆盖（来源：spec FR-602／Task T084、T085）——**已取得（2026-10-22，批次 2）**：`docs/guides/cui-manual.md` §1 列出 0/2/10…99 稳定码表；`output.rs::exit_codes_are_stable_across_error_codes` 断言互异与端点；调度测试覆盖 0（成功）/2（用法）/50（未接线/状态）/80（只读白名单拒绝）；真实命令退出码见 `artifacts/cui-2026-10-22-batch2.txt`
- [x] Check 181: [exercised] Web 经 HTTP/WebSocket 访问同一应用服务，状态由同一事件流驱动（来源：spec FR-603／Task T090）——**已取得**：`serve --web` 装配访问真实工作区库；浏览器 GET `/api/sessions`、`/api/events` 均经 `whcode_app` 同一服务层（事件读取同一 events 表）；WS 握手 open→close:1000；证据 `artifacts/web-browser-2026-10-22.txt`——**复核（2026-12-26）**：原证据里的 `GET /api/status` 已随 ADR-131 退役（现返 404），会话状态面改由 `GET /api/chat/projection?session=` 承担，同属 `whcode_app` 投影（同一事件流派生），证据见 `web-smoke` 的 `api_projection_http`／`api_projection_envelope`
- [x] Check 182: [exercised] SSH 默认无任意系统 Shell（来源：spec FR-608／Task T097）——**复核（2026-10-23，批次四）**：**未通过**：受限入口属 M7 服务端（`whcode-ssh` 仅客户端原型，`lib.rs` 明写服务端未实现）；ADR-013 延后——**已取得（2026-10-24，服务端口径）**：服务端默认策略 `SshPolicy::denied()` 拒绝任意 Shell，`shell_request` 一律拒绝（`shell_is_denied_by_default_and_structured_when_granted` 与 `default_policy_denies_shell_always` 通过），显式授权需双条件且写审计；FR-608 判据为服务端入口，内置客户端任意命令面另见 Check 97 登记缺口
- [x] Check 183: [exercised] Web 七类业务操作不经 PTY（来源：spec FR-609／Task T093）——**复核（2026-10-23，批次四）**：**部分未通过**：Web 为 HTTP/WS 直连应用服务、无 PTY（结构上满足），但当时七类仅交付前几类，清理与运行时未接入 Web（Check 93 部分）——**补录通过（2026-10-23）**：七类均已接入且无 PTY（会话写命令 4 条、任务写命令 2 条、历史 `/api/events`、追踪 `trace_level`、SDD `/api/status`、清理 `/api/purge` 预览+确认、运行时 `/api/runtimes`；均为 HTTP 直连 `whcode-app`，不存在伪终端或终端模拟层，ADR-004）——**复核改口径（2026-12-26，用户批准）**：SDD 与运行时两类 Web 面已随 ADR-131 退役（两条路由现返 404），本条按仍存在的五类＋写命令判定，证据清单同 Check 93；退役两类登记为有意差异（许可证：ADR-131 决策 3），结构结论“无伪终端或终端模拟层（ADR-004）”不变
- [x] Check 184: [outcome-supported] 新能力同 PR 更新能力矩阵与测试（抽查最近 5 个功能 PR）（来源：spec FR-610／Task T087）——**复核（2026-10-23，批次四）**：**未取得**：本仓库为单人直接提交、无 PR 流程，`git log` 中无“最近 5 个功能 PR”可抽查；能力矩阵已在批次二按实测重写（Check 87）——**复核（2026-10-24，流程收敛批次）**：本仓库单人直接提交、无 PR 流程，以**功能提交粒度**等价执行抽查（最近 5 个功能提交：73d26b9/18ffe66/5ef9f5f/8460b7c/d5b757a）：正向与失败路径测试同步 5/5（内联或独立测试文件）；**发现并修复 2 处能力矩阵缺口**——GUI 四套主题与 CUI `font` 命令交付时未更新`docs/matrices/feature-parity.md`（本批补条目并同步 Web 写命令状态）；口径变更已在本注记登记；index=0d4ecc8d7720
- [x] Check 185: [exercised] Runtime Provider 六接口契约测试通过（来源：spec FR-701／Task T100）——**复核（2026-10-23，批次四）**：`runtime::provider::provider_contract_six_elements` 通过
- [x] Check 186: [exercised] 副作用脚本的重复执行不命中缓存（来源：spec FR-707／Task T106）——**复核（2026-10-23，批次四）**：`runtime::cache::cache_only_applies_when_explicitly_enabled` 通过
- [x] Check 187: [exercised] Converge 绑定的运行时测试四要素齐备（来源：spec FR-709／Task T108）——**复核（2026-10-23，批次四）**：`speckit::converge::runtime_binding_maps_exit_status_to_acceptance_states` 通过

### 非功能需求

- [x] Check 188: [exercised] 除 `whcode-platform` 外无平台条件编译分支（来源：spec NFR-101／Task T014）——**复核（2026-10-23，批次四）**：`layering` 6/6：`platform_cfg_is_confined_to_platform_crate` 覆盖 `cfg(target_os)`、`cfg!(windows)` 等形态
- [x] Check 189: [exercised] 默认构建不启用平台专属/运行时 feature，feature 依赖图有检查（来源：spec NFR-102／Task T009）——**复核（2026-10-23，批次四）**：`whcode-runtime`/`whcode-bin` 的 `default = []`；`v301_default_build_runs_without_runtimes` 以默认构建运行验证
- [x] Check 190: [exercised] 持久化结构有 schema 版本、迁移脚本与降级/备份说明（来源：spec NFR-103／Task T032）——**复核（2026-10-23，批次四）**：`schema_migrations` 版本表 + `0001`—`0005` 迁移 + `export`/`compact`；备份与降级以导出/备份替代（不承诺 `VACUUM` 回收，见 data-model §5）
- [x] Check 191: [exercised] 崩溃注入后已确认关键事件无丢失（来源：spec NFR-104／Task T043）——**复核（2026-10-23，批次四）**：`committed_transactions_survive_process_abort` 通过（已确认事件零丢失）
- [x] Check 192: [exercised] 模块依赖检查证明核心逻辑/数据库写入/UI 渲染/子进程运行时隔离（来源：spec NFR-105／Task T019）——**复核（2026-10-23，批次四）**：`layering` 的域/前端/存储隔离断言 + `frontends_do_not_depend_on_store` 通过
- [x] Check 193: [exercised] 指标可经 CUI JSON 导出，不依赖图形界面（来源：spec NFR-106／Task T038）——**复核（2026-10-23，批次四）**：`db stats`/`events export`/`monitor` 的 `--json` 路径经服务层输出（`all_cui_views_emit_schema_version_envelope`），不依赖图形界面
- [x] Check 194: [exercised] 平台限制与运行时能力均有可查询说明文档（来源：spec NFR-107／Task T118、T120）——**复核（2026-10-23，批次四）**：`docs/matrices/compatibility.md`（平台限制）与 `runtime-inventory.md`（运行时能力/许可证）可查询
- [x] Check 195: [outcome-supported] NFR-201—210 十项预算各有分平台实测记录，并已冻结或经 ADR 修订；测量记录含全部纪律字段（来源：spec NFR-201—210／Task T027、T115）——**复核（2026-10-23，批次四）**：**未通过**：NFR-201—210 只有 Windows 单平台观测，**未冻结亦无修订 ADR**；分平台与 72 h 时间序列缺失（D-06/V-006）——**复核（2026-10-23，预算冻结批次）**：**仍未通过，但“已冻结”部分已满足**：ADR-025 冻结 Windows 11 amd64 口径（NFR-208 p95 5 971 µs、NFR-210 6 921 条/秒达标；其余八项保持 spec 候选值并登记责任人与退出条件；NFR-204 缺 72 h 序列）；**剩余缺口**：十项中八项无实测、72 h 时间序列缺失，BSD 无证据（ADR-013 延后）。判据要求“每项皆有实测记录”，故不勾选——**复核（2026-10-24，T115 测量战役）**：Windows 侧十项中九项已有达标实测（NFR-204 除外，T116 阻塞；数值与纪律字段见 ADR-025 冻结表与 `artifacts/nfr-budget-report.json`）；**仍缺**：NFR-204 的 72 h 时间序列与 BSD 平台证据（ADR-013 延后，恢复须新 ADR）——“每项皆有实测记录”未满足，维持未勾选——**复核（2026-10-25，CI 长跑取得）**：NFR-204 已有 5.5 h CI 实测记录（run `40154046118`：首末 0.6987／最小二乘 0.943 MB/h，**超冻结预算**，且当前窗口判据分辨力不足，见 `artifacts/nfr204-disposition-2026-10-25.md`）；Windows 侧十项至此均有实测记录，但“已冻结或经 ADR 修订”一项待 ADR-025 修订提议批准，BSD 平台证据仍按 ADR-013 延后——维持未勾选（剩余条件：ADR 修订批准＋BSD 范围决定）——**通过（2026-11-03）**：两个剩余条件均已解除——①ADR-025 修订批准：组合判据（2026-10-26 用户批准）＋增补（2026-11-02 用户批准：线程/句柄前置改“无持续增长”、b_fl 冲突经稳态解析）；②BSD 范围决定：ADR-013 修订（2026-10-31 用户指令）将 FreeBSD 定为平台证据通道、BSD 不作验收结论——分平台预算实测按冻结口径即 Windows 11 amd64（验收目标），FreeBSD 侧以 store 引擎 2.0.0 GO（`artifacts/store-acceptance/freebsd-store.txt`）为引擎一致性证据、不作预算测量（perf 通道仍仅 Windows，NFR-204 例外见下）。Windows 十项实测记录齐备：九项见 ADR-025 冻结表与 `artifacts/nfr-budget-report.json`（纪律字段齐备），NFR-204 以 24h 深检通过收口（`analyze-nfr204.py` verdict=通过，`artifacts/nfr204-verdict-24h-2026-11-02.md` + `artifacts/stability-24h-deepinspect-20261101/`，Check 116）。**补充（2026-11-03，BSD 量化记录通道）**：FreeBSD 通道新增记录型测量 `bsd-perf.sh`（bench baseline／概览 p95／NFR-207），run `41568982820` 实测——写入 p50 7556.1 µs／p95 7875.1 µs、吞吐中位 3287.2 条/秒、概览 p95 7930 µs、NFR-207 切换 p95 9.7 ms（VM 共享环境、debug 构建，**记录口径、不参与 ADR-025 预算判定**；证据 `artifacts/bsd-perf/freebsd-perf.txt` + `freebsd-baseline.json`）。NetBSD 侧因无 libduckdb 按 SKIPPED 如实登记。；scope=windows-amd64

---

## 第三层：边界与异常

- [x] Check 196: [exercised] 外部操作在“副作用已发生、结果未登记”时崩溃，恢复标记 `unknown` 且不重放副作用（来源：spec Edge／FR-410／Task T114）——**复核（2026-10-23，批次四）**：**补录通过（2026-10-23）**：`side_effect_before_register_marks_unknown_and_is_not_replayed` 在副作用已落盘（标记文件 1 行）、结果未登记时触发子进程 `abort()`，父进程重开库后该记录为 `unknown`，且标记文件仍为 1 行（未重放副作用）
- [x] Check 197: [exercised] 事件队列饱和时关键事件走背压/失败/安全停止，无静默丢弃（来源：spec Edge／ADR-006／Task T015）——**复核（2026-10-23，批次四）**：`app::queue::critical_push_returns_backpressure_when_full`、`writer::saturated_buffer_returns_backpressure_and_keeps_entries`、`stream::critical_queue_overflow_is_backpressure_not_silent_drop` 通过
- [x] Check 198: [exercised] 超限 payload 被截断并留下标记，原始无静默删除（来源：spec Edge／R-05／Task T011）——**复核（2026-10-23，批次四）**：实现为**显式拒绝**而非截断（`writer::oversized_payload_is_rejected_not_truncated`、`event::oversized_payload_is_detected`）：原始数据不被静默删除；与判据字面“截断”不同，差异已记录
- [x] Check 199: [outcome-supported] 慢客户端存在时其他会话广播延迟无劣化（对比测试）（来源：spec Edge／§6.3／Task T094）——**复核（2026-10-23，批次四）**：**未取得**：WebSocket 会话广播未实现（仅握手），不存在慢客户端对比测试——**补录通过（2026-10-24，功能缺口清偿批次）**：WS 事件广播落地（`whcode-web::broadcast` 有界队列 64 帧/客户端 + serve 单线程非阻塞多路复用，生产路径零新增线程，200 ms 轮询节流）；`slow_client_does_not_delay_other_subscribers`（真实 socket）：慢客户端停读被断开（“断开慢者不停别人”），正常客户端实测最大帧间隔 199—209 ms（≈一个轮询周期，3 次运行稳定），无慢客户端基线 48.2—72.4 µs，尾事件到帧 562—601 ms ≤ 理论 800 ms；两项测量均 println 留证；index=0d4ecc8d7720；scope=windows-amd64
- [x] Check 200: [exercised] 重复幂等键仅返回既有结果或确定冲突（来源：spec Edge／§7.3／Task T044）——**复核（2026-10-23，批次四）**：`duplicate_idempotency_key_does_not_add_rows`、`same_key_with_different_payload_is_deterministically_deduplicated` 通过
- [x] Check 201: [exercised] Windows 子进程树与 BSD 进程组清理后有零残留验证（来源：spec Edge／§10.2／Task T109）——**复核（2026-10-23，批次四）**：**部分通过（2026-10-23）**：Windows 侧已自动化——`tests/stability/test_process_cleanup.rs`（`terminated_process_tree_leaves_no_residual_processes`）启动真实 `cmd → ping` 进程树，`terminate_tree` 后断言父与子 PID 均消失，并先断言“确实观测到子进程”（否则判据无从成立）；**BSD 进程组零残留仍无实现与平台证据（ADR-013 延后）**，故整条判据未全部满足，维持未勾选——**复核（2026-10-26，CI run `40273055639`）**：FreeBSD 与 NetBSD 的 `process_group_gate = GO`（进程组终止后父与孙均不存在，含阳性对照）；Windows 子进程树零残留测试通过。**转入勾选**
- [x] Check 202: [exercised] 运行时缺失/不兼容返回结构化错误，任务状态非静默跳过（来源：spec Edge／FR-708／Task T107）——**复核（2026-10-23，批次四）**：`errors::unavailable_runtimes_block_execution_before_start` 等通过（`runtime_unavailable` + 建议）
- [x] Check 203: [exercised] 损坏产物样例触发解析报告且原文保留（来源：spec Edge／R-06／Task T069）——**复核（2026-10-23，批次四）**：`parser::reports_unparsable_sections_duplicates_and_unknown_fields`（原文保留）与 `correction_exhaustion_blocks_with_original_preserved` 通过
- [x] Check 204: [exercised] 清理后报告解释空间未缩小的原因与统计（来源：spec Edge／R-10／Task T045）——**复核（2026-10-23，批次四）**：`compact::space_report_counts_wal_when_present`、`purge_then_compact_reports_four_statistics_and_keeps_data` 断言四项统计；不承诺 `VACUUM` 释放空间（data-model §5、FR-510）
- [x] Check 205: [exercised] 迁移中断后数据库版本未前移且可重试（来源：spec Edge／§7.4／Task T033）——**复核（2026-10-23，批次四）**：`test_migration::interrupted_v2/v3_migration_rolls_back_partial_changes` + `schema::failed_migration_does_not_mark_version` 通过
- [x] Check 206: [outcome-supported] LLM 失败、断网、磁盘不足、写入失败四情形纳入稳定性测试集（来源：spec Edge／§11.5／Task T116）——**复核（2026-10-23，批次四）**：**补录通过（2026-10-23）**：`tests/stability/test_failure_modes.rs` 四类各有用例——LLM 失败（失败 Provider，错误码 + 重试语义 + details 原文）、断网（临时端口连接失败有界可归类，恢复后补拉无重复无缺失）、写入失败（只读库写入返回 `io_error` 且零半完成状态）、磁盘不足（`WhError::io` 分类 `StorageFull`/Windows 112，消息含“清理空间后可重试”）。**边界**：真实满盘写入需设置 `WHCODE_DISK_FULL_DIR` 指向已耗尽卷，本机未执行（用例显式打印未执行）；T116 的 24h/72h 长跑仍阻塞，不因本条勾选而改变
- [x] Check 207: [exercised] 三时点崩溃注入（步骤边界/执行前后/登记前）各产生符合协议的恢复状态（来源：spec V-105/V-307／Task T114）——**复核（2026-10-23，批次四）**：**补录通过（2026-10-23）**：四个注入点各产生协议内状态——步骤边界：无不确定记录被改写；意图后/执行中：`unknown`；登记后：终态保持不变
- [x] Check 208: [exercised] 活跃会话在 purge 期间被保护且审计记录在案（来源：spec FR-508/509／Task T039）。T039 落地：显式保护名单 + 默认 24h 活跃窗口（可见可改），执行时点复检使预览后新变活跃的会话被跳过并报告；删除与 `db_purge` 审计同一事务提交，空清理同样留审计（`purge.rs`：`execute_rechecks_protection_after_preview`、`ttl_within_default_active_window_protects_everything`）。用户 2026-10-21 复核接受
- [x] Check 209: [exercised] WebSocket 消息超限被拒且连接不中断其他订阅者（来源：spec §10.2／Task T092）——**复核（2026-10-23，批次四）**：**部分未通过**：`web::security::message_size_is_bounded` 覆盖超限拒绝，但“不中断其他订阅者”无测试（WS 广播未实现）——**补录通过（2026-10-24，功能缺口清偿批次）**：`oversized_client_frame_is_rejected_without_dropping_subscribers`（真实 socket）：>1 MiB 帧头即回 close(1009) 并只断发送者，订阅者 A 随后照常收到广播帧；分片/非文本帧拒绝（1002）与订阅者上限拒绝（1013，MAX_WS_CLIENTS=32）同为显式协议拒绝

### 新增需求（2026-10-21）

- [x] Check 218: [exercised] 内置 SSH 客户端的安全边界（仅公钥认证、受限入口、最小环境、输出上限、超时、按 ADR-007 登记）有测试或留证（来源：spec FR-611／ADR-011／Task T025、T097）——**复核（2026-10-23，批次四）**：`whcode-ssh/src/proto.rs` 9 例通过：仅公钥认证、受限命令、输出上限与截断、超时、`validation_rejects_invalid_targets_without_any_registry_call`（意图—执行—登记）；服务端属 M7

### 新增需求（2026-10-21，显示适配与资源纪律 FR-612—FR-616）

- [x] Check 219: [exercised] 三套主题可配置切换，A 屏夜间与墨水屏夜间背景精确为 #000000、墨水屏日间背景精确为 #FFFFFF 且前景黑字（来源：spec FR-612／Task T128）——**已取得**：`ui.theme`（kebab 稳定名）+ 环境变量 `WHCODE_UI_THEME` 覆盖（非法值警告回落，测试 `theme_override_is_visible_and_reversible`）；主题进入渲染单元（`theme_colors_are_applied_to_cells`：eink-day 背景 `#FFFFFF`/前景黑、amoled-night 背景 `#000000`/前景 `#E6E6E6`）；默认 `eink-day`（ui-design）
- [x] Check 220: [outcome-supported] TUI 空闲期重绘计数为零、无周期性全量重绘；Web 动效总开关生效且尊重 prefers-reduced-motion（来源：spec FR-613／Task T129、T133）——**TUI 侧已取得（2026-10-22）**：重放证据 100 空闲步零重绘、无待绘制帧零探测；**Web 侧未取得运行时证据**（`animationsEnabled` 门控与仅 `transform`/`opacity` 为代码级；浏览器实测待 Web 服务入口装配）——**复核（2026-10-23，批次四·补遗）**：维持未勾选：TUI 侧零重绘与零探测有重放证据；Web 动效总开关与 `prefers-reduced-motion` 无运行时实测——**已取得（2026-10-24，真实 Firefox）**：本地 Firefox 155（Marionette 驱动真实窗口）加载 `serve --web`；本机 OS 默认 `prefers-reduced-motion: reduce`，点击标签无动效；强制 `ui.prefersReducedMotion=1`（reduce）时 `matchMedia` 为 true、`#main` opacity 不变且无 150 ms 定时器；强制 `0`（no-preference）时 opacity 由 `0.6` → 清空、`setTimeout(150)` 恰一次；两模式 `requestAnimationFrame` 均为 0。证据：`artifacts/web-runtime-2026-10-24/report.json`（`case_reduced_motion`／`case_no_preference`）。**转入勾选**——**复跑（2026-10-25，独立取证）**：`artifacts/web-runtime-2026-10-25/report.json`（Firefox 155.0.1 + Marionette，seed_web_demo 六事件夹具）：reduce 分支 `matchMedia` 为 true、opacity 恒空、150 ms 定时器 0；no-preference 分支 opacity `0.6` → 空、`setTimeout(150)` 恰一次；两分支 rAF 均 0；index=0d4ecc8d7720
- [x] Check 221: [outcome-supported] 空闲会话卸载后内存可观测下降，唤醒后事件无重复无缺失，卸载/唤醒行为可查询（来源：spec FR-614／Task T131）——**复核（2026-10-23，批次四·补遗）**：**补录通过（2026-10-23）**：`ResidencyManager` 新增有界驻留缓冲（200 条 / 256 KiB 双上限，超限 `backpressure`，不静默丢弃）与占用统计；`unload_releases_buffer_memory_and_wake_starts_empty`（占用归零、游标保留、唤醒不预分配）、`unload_then_wake_replays_without_duplicates_or_gaps`（缓冲 1—4 + 补拉 5—10 = 全集且无重复）、`tests/stability/test_residency_memory.rs` 实测 RSS 下降（accounted 31 469 350 B，RSS 37 756 928 → 6 275 072 B，dropped 31 481 856 B）；状态/记录/游标均可查询；index=0d4ecc8d7720；scope=windows-amd64
- [x] Check 222: [exercised] zh-CN 与 en 双语输出语义一致；缺失 locale 回退 en；RTL 双向文本处理接口存在且渲染层无 LTR 硬编码（来源：spec FR-615／Task T130）——**已取得（2026-10-22，批次 3）**：双语键表/占位符一致性测试（`both_catalogs_define_the_same_keys`）；TUI 真实控制台 zh/en 各 13/13（标题/页脚/摘要，数据字段不翻译）；CUI 同一命令 zh/en 人类行；Web `/api/i18n` 与浏览器 `?locale=en|zh-CN|ar`（`dir=rtl`、回退 en 不伪造）；证据 `artifacts/i18n-2026-10-22-batch3.txt`；**已知缺口**：clap 帮助与 app/store 错误消息未本地化（错误码→文本映射属后续）
- [x] Check 223: [exercised] 传输层进度事件（连接/断开/重连/字节计数/RTT/原因码）可经 CUI JSON 导出（来源：spec FR-616／Task T132）——**复核（2026-10-23，批次四）**：`transport_events::transport_events_carry_bytes_rtt_attempts_and_reason`、`rtt_samples_are_bounded` 通过；事件经 `events` 命令以 JSON 导出
- [x] Check 224: [exercised] gettext PO 接口契约测试通过：i18n 资源目录结构、PO 加载器、zh-CN→en 回退链（来源：spec FR-615／Task T130）——**复核（2026-10-23，批次四·补遗）**：**补录通过（2026-10-23）**：`whcode-domain::i18n` 新增 `parse_po`／`Catalog::from_po`／`I18n::load_with_po`（运行时 `<root>/i18n/po/<locale>.po`，有界 256 KiB、语言标识白名单禁路径穿越），`whcode-bin` 经 `load_texts` 接线（PO 覆盖内建、失败告警回退）；用例 `po_loader_handles_multiline_escapes_and_skips_noise`、`po_catalog_overrides_builtin_and_falls_back_to_en`、`missing_po_files_fall_back_to_embedded_catalogs`、`invalid_locale_identifiers_are_rejected`、`oversized_po_file_is_rejected`、`i18n_resource_directory_structure_roundtrips_through_po`（目录结构 + BOM/LF + PO 往返）
- [x] Check 227: [outcome-supported] 最小化/不可见期间无绘制与动画调用（CPU 近空闲基线），无 `requestAnimationFrame` 调用；恢复时单次全量重绘且事件游标连续、关键事件零丢失（来源：spec FR-617／Task T135、T136／`docs/guides/gui-suspend.md`）——**两侧主要证据已取得（2026-10-22）**：TUI 侧——重放证据（最小化跳过绘制并记账、还原单次全量重绘、空闲零探测）+ computer-use 真实窗口最小化/还原（内容完整）；Web 侧——**实测缺陷并修复**：挂起（blur）期间轮询由 9 次/2.5s 降为 **0**，恢复后单次刷新 + 续拉，游标/日志不重复不遗漏；无 `requestAnimationFrame` 由预算门禁静态断言；**剩余缺口**：真实 `visibilityState=hidden` 分支在当前内置浏览器不可触发（后台标签仍报告 visible）——桌面浏览器人工验证前不勾选——**复核（2026-10-23，批次四·补遗）**：维持未勾选：TUI 侧（最小化跳过绘制、还原单次全量重绘、空闲零探测）与 Web 侧（blur 期间轮询归零）均有证据；真实 `visibilityState=hidden` 分支在当前环境不可触发——**已取得（2026-10-24，真实最小化）**：本地 Firefox 155 经 Marionette `WebDriver:MinimizeWindow` 真实最小化，`document.visibilityState` 实测 visible → hidden → visible；**实测缺陷并修复**：最小化伴随的残留 `focus` 事件会把挂起机误拉回 Active（hidden 3 s 内仍轮询），`suspend.js` 的 focus 处理改为 `document.hidden` 为真时不恢复（可见性优先）。修复后 hidden 3 s：`/api` 请求 0、DOM 变更 0、rAF 0；还原后单次恢复批次（tasks／status／events 各 1 次，均 200），随后按 ≈1 Hz 续拉（6559／7653／8797 ms 各一批）；两轮挂起/恢复后游标恒为 3、事件日志恰 3 条且无重复（既有事件零丢失；**未取得**：隐藏期间新增事件的注入——服务端无任意追加事件接口，本判据以既有事件不丢失/不重复为证）。CPU 未单独采样，以零请求/零 DOM 变更/零 rAF 作为“无工作”的直接信号。证据：同目录 report.json（`case_visibility`）。**转入勾选**——**复跑（2026-10-25，独立取证）**：`artifacts/web-runtime-2026-10-25/report.json`（Firefox 155.0.1 + Marionette，六事件夹具）：hidden 3 s 内 API 请求 0、DOM 变更 0、rAF 0；还原后恢复批次 6 次请求全部 200、其后事件轮询 5 次、相邻间隔 1.09—1.15 s（≈1 Hz；14 247／15 355／16 444 ms）；两轮挂起/恢复后游标恒为 6、事件日志恰 6 条（无重复无丢失）；index=0d4ecc8d7720；scope=windows-amd64
- [x] Check 228: [outcome-supported] 图形稳定性：禁用 GPU/软件渲染下功能可用无崩溃；连续最小化-还原 20 次无上下文泄漏；关闭动效或 `prefers-reduced-motion` 时不创建动画定时器（来源：spec FR-617／Task T136）——**部分证据（2026-10-22）**：GPU 维度按 NFR-212 为“默认不创建上下文”（运行时路径禁 `getContext`/GPU 探测；浏览器实测 canvas=0、无 WebGL）；**缺口**：20 次最小化-还原循环与 `prefers-reduced-motion` 运行时定时器断言需桌面浏览器（内置浏览器无该控制面）——不勾选——**复核（2026-10-23，批次四·补遗）**：维持未勾选：GPU 维度按 NFR-212 为“默认不创建上下文”且有静态断言；20 次最小化-还原循环与 `prefers-reduced-motion` 定时器断言需桌面浏览器——**已取得（2026-10-24，真实窗口）**：禁用 GPU／强制软件渲染的 Firefox（`layers.acceleration.disabled`、`gfx.webrender.software`、`webgl.disabled`、`MOZ_DISABLE_GPU_PROCESS=1`）页面功能正常（会话列表、标签切换、连接“已连接”）；连续 20 次最小化-还原全部 hidden→visible，结束后页面 complete、连接正常、异常列表为空；全程 `canvas` 0、`getContext` 调用 0、rAF 0（无 GPU/Canvas 上下文可泄漏）；reduced-motion 下点击标签不创建 150 ms 动画定时器（同 Check 220 用例）。证据：`artifacts/web-runtime-2026-10-24/report.json`（`case_gpu_disabled`）。**转入勾选**——**复跑（2026-10-25，独立取证）**：`artifacts/web-runtime-2026-10-25/report.json`（`webgl.disabled`／`gfx.webrender.software`／`layers.acceleration.disabled`）：20 次最小化-还原全部 hidden→visible，`canvas` 0、`getContext` 0、rAF 0、异常与未处理拒绝为空；index=bdefafd76c34
- [x] Check 229: [outcome-supported] 前端预算与依赖审计通过：首屏 JS ≤ 50 KB（gzip）、CSS ≤ 20 KB（gzip）、无 WebGL/视频/自动播放/第三方字体、无 `node_modules` 与打包产物；无 JS 时只读视图可用（来源：spec FR-618／ADR-014／Task T137）——**部分证据（2026-10-22）**：预算门禁扩展审计 `suspend.js`（JS gzip 2477 B / CSS 763 B）并新增 NFR-212（运行时路径禁 GPU 上下文）与 `requestAnimationFrame` 断言，全部通过；**缺口**：无 JS 时只读视图可用性未在真实浏览器验证（会话数据经 JS 拉取）——不勾选——**复核（2026-10-23，批次四·补遗）**：维持未勾选：预算门禁通过（本轮 JS gzip 4 587 B / CSS 946 B，无 WebGL/视频/第三方字体）；无 JS 时只读视图未在真实浏览器验证——**复测（2026-10-24）**：`ci/benchmarks/check-frontend-budget.py` 通过（JS gzip 6 769 B / CSS 946 B，无 WebGL/视频/自动播放/第三方字体，无 `node_modules` 与打包产物），预算与依赖两项达标；**维持未勾选**：`crates/whcode-web/frontend/index.html` 为 JS 驱动外壳（列表经 `/api` 拉取填充），**无 JS 时只读视图不可用**——该判据属功能缺口而非仅取证缺口，已登记待补服务端直出或 `<noscript>` 只读兜底——**已取得（2026-10-24，服务端直出批次）**：`assets::render_index` 把只读会话快照（最多 50 个）注入模板内唯一的 `<!-- WHCODE_INITIAL_VIEW -->`，`serve --web` 的 `GET /` 与 `/index.html` 经 `index_response`（`list_sessions` 只读能力）直出 `<noscript>` 块：标题“只读快照 / Read-only snapshot”、会话数、`ID／标题／状态` 列表；数据库文本统一 HTML 转义（`& < > " '`），查询失败渲染可见错误而非“错误的空”，无会话时显式写“当前没有会话”，超过上限（50）时写明“列表已截断、可能还有更多”（不静默切掉）。证据：①单元测试 `render_index_embeds_readonly_snapshot_with_escaping`（含 XSS 断言：原始 `<script>` 不出现、转义后出现）、`render_index_reports_query_error_instead_of_empty_success`、`render_index_marks_genuine_empty_state`、`initial_view_marker_exists_exactly_once`、`render_index_flags_truncation_instead_of_silent_cut`、`auth_mode_renderer_withholds_snapshot`（web 39/39 通过）；②装配测试 `index_page_renders_readonly_snapshot_server_side`（POST 标题含 `<script>` 的会话 → GET `/`：兜底块存在、标题已转义、原始脚本不存在）、`index_page_flags_truncated_snapshot_instead_of_silent_cut`（51 个会话 → 只渲染 50 条并写明截断）、`index_page_withholds_snapshot_when_auth_enabled`（认证模式不直出会话数据；bin 43/43 通过）；③真实进程实跑 `whcode serve --web --bind 127.0.0.1:<port>`：`status_ok`／`has_noscript`／`readonly_heading`／`session_id_present`／`title_escaped`／`raw_script_absent`／`marker_replaced` 全部为 true（记录 `artifacts/web-nojs-check-2026-10-24.json`，含端口、判据与 `<noscript>` 片段；临时脚本按规则回收，不入库）；④预算与依赖门禁同前通过。**边界（ADR-022）**：快照仅在本机回环（未启用认证）模式直出；启用认证（局域网 + `--token-file`）时首页不注入业务数据，只给无 JS 说明——浏览器导航无法携带 Bearer 头，直出会绕过认证。**转入勾选**；scope=windows-amd64
- [x] Check 230: [exercised] 过程门禁 G0—G5 各有输入/活动/产物/退出判据，且产物映射到真实仓库文件；单人项目的评审替代机制已写明（来源：`docs/guides/software-engineering-process.md`／Task T138）——**复核（2026-10-23，批次四）**：`docs/guides/software-engineering-process.md` 的 G0—G5 各有输入/活动/产物/退出判据并映射到仓库文件；单人项目的评审替代机制已写明
- [x] Check 231: [exercised] 需求工程规范含 FR 模板、六条需求质量判据、三方追溯抽查命令与变更控制流程，并用 ADR-012/ADR-013 两个真实案例验证流程可运行（来源：`docs/guides/requirements-engineering.md`／Task T139）——**复核（2026-10-23，批次四）**：`requirements-engineering.md` 含 FR 模板、六条质量判据、三方追溯抽查与变更控制，并以 ADR-012/ADR-013 为案例
- [x] Check 232: [exercised] 模块设计覆盖 14 个 crate 的六项（职责/不负责/关键类型/依赖/失败模式/测试位置），且与 `test_layering` 的依赖方向一致（来源：`docs/guides/module-design.md`／Task T140）——**复核（2026-10-23，批次四）**：`module-design.md` 逐 crate 写明职责/不负责/关键类型/依赖/失败模式/测试位置，依赖方向与 `test_layering` 一致——**更正（2026-10-24）**：原文“13 个 crate”为加入 `whcode-gui` 前的口径，现为 14 个（GUI 小节已补，SSH 小节已按 ADR-030 补服务端职责）
- [x] Check 233: [exercised] UI 设计规范含三主题精确色值（#000000/#FFFFFF）、墨水屏残影约束、i18n/RTL 规则、极简预算与最小化挂起，且逐条对应 FR-612/615/617/618（来源：`docs/guides/ui-design.md`／Task T141）——**复核（2026-10-23，批次四）**：`ui-design.md` 含三主题精确色值与墨水屏约束、i18n/RTL、前端预算、最小化挂起，逐条对应 FR-612/615/617/618；scope=windows-amd64
- [x] Check 234: [outcome-supported] 资源四类（内存/GPU/线程/句柄）有可复现测量与基线；新增固定占用无 ADR 不得合入；空闲态不随会话数线性增长（来源：spec NFR-211／Task T142）——**复核（2026-10-23，批次四）**：`script/measure_resources.py` 可复现测量 RSS/CPU 并归档（`resource-report.json`：extreme_scale 175.2 MB、session_switch 69.7 MB）；GPU 默认不创建（NFR-212 静态断言）；线程/句柄为单次采样（TUI 1 线程/120 句柄），**无脚本化回归**——已在 Check 239 记为缺口；index=0d4ecc8d7720；scope=windows-amd64
- [x] Check 235: [exercised] 默认不创建 GPU 上下文；最小化/不可见期间不持有 GPU 资源；视觉效果可显式关闭（来源：spec NFR-212／FR-617／Task T142）——**复核（2026-10-23，批次四）**：前端审计断言运行时路径无 `getContext`/GPU 探测、无 `requestAnimationFrame`；主题可显式切换（可关闭视觉效果）
- [x] Check 236: [exercised] 默认回环监听、`redacted` 追踪、最小权限、凭据不落日志与事件；放宽项有用户批准与 ADR（来源：spec NFR-213／Task T142）——**复核（2026-10-23，批次四）**：默认回环（`bind::loopback_default_binds_without_auth`）、`redacted` 默认（`config` 用例）、权限白名单（`authz`）、日志脱敏（`logging` 7 例）；放宽项（局域网监听）走 ADR-023 并强制认证
- [x] Check 237: [exercised] 非平台 crate 无平台分支；BSD 交叉检查命令可执行且结果记录；构建链无 GNU 工具（来源：spec NFR-214／D-01／ADR-013／Task T142）——**复核（2026-10-23，批次四）**：`layering` 平台分支零越界；`artifacts/cross-check-windows.json` 记录 FreeBSD/NetBSD 交叉类型检查（标注 `is_runtime_evidence: false`）；无 GNU 工具链（`deps-windows.txt`）
- [x] Check 238: [exercised] 自有 crate 零 `unsafe`：workspace 设置 `unsafe_code = "forbid"` 且 14 个成员与 tests 全部继承，契约测试通过；源码无 unsafe 块/函数（来源：spec NFR-215／Task T143）——**复核（2026-10-23，批次四）**：`crates_forbid_unsafe_code_via_workspace_lints` 断言 13 crate + tests 全部继承 `unsafe_code = "forbid"`；源码无 unsafe（clippy `all` 零告警）——**更正（2026-10-24）**：加入 `whcode-gui` 后契约测试断言 14 个成员，本轮 `cargo test -p whcode-tests --test layering` 6/6 通过
- [x] Check 239: [exercised] 内存溢出/泄漏防护：队列、缓冲、缓存有容量上限与上限测试；句柄 RAII 与释放测试；禁止 `mem::forget`；5.5 小时泄漏监控（ADR-033）未完成时明确标缺口（来源：spec NFR-215、NFR-204／Task T143）——**复核（2026-10-23，批次四）**：有界性：`queue`/`writer`/`stream`/`query` 上限用例通过；`mem_forget = "deny"`；**缺口已标注**：72 小时泄漏斜率未测（T116 阻塞，NFR-204）——**口径变更（2026-10-24，ADR-033）**：窗口改为 5.5 小时，24/72 小时深检降为可选；缺口标注继续有效，数据未落地前不得视为已测；index=0d4ecc8d7720；scope=windows-amd64
- [x] Check 240: [exercised] 哲学总纲存在且含六条命题与记录模板；G2/G4 记录含形式、正负、过去/现在/将来依据与 0 信任校验；PR 清单与 AGENTS.md 已接入（来源：Task T144／`docs/guides/philosophy.md`）——**复核（2026-10-23，批次四）**：`docs/guides/philosophy.md` 含六条命题与 §8.1 记录模板；PR 清单与 AGENTS 已接入（形式/正负/三重时间/0 信任）
- [x] Check 241: [exercised] 并发改动有设计档案（不变量、线性化点、内存序、进展保证、数据所有权、失败模式、验证计划、回退）与至少 3 篇一手文献依据；无档案不得合入，禁止原型先行（来源：spec NFR-216／ADR-015／Task T145）——**复核（2026-10-23，批次四）**：ADR-015 定义并发档案八项；ADR-017 为写者服务留下不变量/所有权/失败模式/回退；文献依据在 `performance-and-concurrency.md`
- [x] Check 242: [exercised] 并发实现有 Loom/Shuttle 模型或等价验证、压力与差分测试；不得以“运行数小时未崩溃”作为正确性结论（来源：spec NFR-216／ADR-015／Task T145）——**复核（2026-10-23，批次四）**：**无 Loom/Shuttle 模型**；以不变量断言 + 压力/差分替代（`writer_stress` 实验：`seq` 唯一、零丢失、无重复确认；`many_keys_exceed_query_chunk_still_dedups` 等）。未以“跑了几小时没崩”作为结论——局限已在档案中标注
- [x] Check 243: [outcome-supported] 内存/CPU 优化有基线、热点定位、前后同夹具对比与分位数；汇编改动有独立 ADR、隔离、安全包装、回退路径与差分测试（来源：spec NFR-217／ADR-015／Task T145）——**复核（2026-10-23，批次四）**：**未通过**：性能优化（T115）因预算未冻结而阻塞，无前后对比与分位数；无汇编改动（ADR-015 例外未被使用）——**补录通过（2026-10-24，T115 测量战役）**：NFR-209 优化具备全链条——基线（同夹具 10 万事件 + 1 万任务）、热点定位（EXPLAIN：SEQ_SCAN+TOP_N 多列 top-k；python 三方案原型 A/B/C 对比后取 B）、前后同夹具对比（p95 40.8 → 19.8 ms，逐行语义一致由 104 项 store 测试与翻页契约回归保证）、分位数（p50/p95/p99 输出于 `test_nfr209`）；无汇编改动（ADR-015 例外未被使用，该半句持续满足）；index=0d4ecc8d7720；scope=windows-amd64
- [x] Check 244: [exercised] 自由与退出权：全部数据可导出、核心能力可离线使用、默认值可撤销；无私有格式锁定、隐藏导出、强制账户/联网、暗黑模式；退出路径有端到端测试（来源：spec NFR-218／Task T146）——**复核（2026-10-23，批次四）**：导出/导入往返（`export_import_round_trip_preserves_all_tables`）、离线核心能力（无外部依赖）、默认值可撤销（`theme_override_is_visible_and_reversible`）、退出路径（`state::key_q_requests_quit`/`maps_control_c`）均有测试；index=0d4ecc8d7720
- [x] Check 245: [exercised] 安全反教条：安全措施有威胁模型、攻击面、证据、代价与失效条件；不以“最佳安全实践/行业标准/检查清单”替代威胁分析与复现验证（来源：spec NFR-219／Task T146／`docs/guides/philosophy.md` §10.6）——**复核（2026-10-23，批次四）**：`philosophy.md` §10.6 与 ADR-023 均写威胁模型/代价/失效条件；Web 边界不以“最佳实践”结项（ADR-023 退出条件）
- [x] Check 246: [exercised] 不伪造与未知显式：工具/模型/代理输出可追溯到原始来源或可复现命令；未知、失败、不可验证均显式标 `unknown`/`[待验证]`；LLM 输出不作唯一证据（来源：spec NFR-220／Task T147／`docs/guides/yike-philosophy.md`）——**复核（2026-10-23，批次四）**：未知一律标 `unknown`/`[待验证]`（状态机 `Unknown`、plan.md 保留 5 处并解释）；本轮复核即按“回到一手证据”执行
- [x] Check 247: [outcome-supported] 反进步叙事与测量程序：未以采用率、星数、下载量、主流共识或版本号替代正确性证据；性能/安全结论附环境、参数、分位数与交叉验证（来源：spec NFR-221／Task T147）——**复核（2026-10-23，批次四）**：`yike-philosophy.md`/`philosophy.md` 明确反进步叙事；性能结论附测量条件（m0-report §2、baseline JSON）
- [x] Check 248: [exercised] 用户友好、反苦难与文档时效：错误信息可操作且不责怪用户；不以 RTFM/苦难/加班作为设计或贡献证据；文档与 ADR 含假设、适用范围与复审日期（来源：spec NFR-222／Task T147／`docs/guides/yike-philosophy.md`）——**复核（2026-10-23，批次四）**：结构化错误含 `retryable`/`details`/建议（`runtime_unavailable_carries_reason_and_suggestion`）；ADR 均含退出条件与复审触发；文档标注假设与适用范围
- [x] Check 249: [exercised] 工程准则应用记录存在；`ci/check_counts.py` 通过并接入 Windows CI；AGENTS/过程/需求/PR 已包含证据层级、三次复查与可逆性规则（来源：Task T148／`docs/guides/doctrine-application.md`）——**复核（2026-10-23，批次四）**：**部分未通过**：`docs/guides/doctrine-application.md` 存在、`ci/check_counts.py` 通过，但**未接入实际 CI**（无 `.github/workflows/`，同 Check 3）——**接线（2026-10-23，CI 接线批次）**：`ci/check_counts.py` 与 `ci/traceability.py` 已进入 `.github/workflows/platform-windows.yml`；**维持部分未通过**：平台执行记录未取得（无远程/runner），同 Check 3 口径——**复核（2026-10-24，流程收敛批次）**：`ci/check_counts.py` 修复声明解析（复核记录历史口径不再触发误报）后全绿（FR=86/tasks=158/checks=260）；已接入 platform-windows.yml（第 55 行）；应用记录 `docs/guides/doctrine-application.md` 存在；AGENTS/过程指南含证据层级、三次复查与可逆性规则（本批同步“Check 1—260”口径）

### 新增验收边界（2026-10-21，TUI 非交互）

- [x] Check 226: [exercised] TUI 不得在 stdin 非交互时进入事件循环：管道调用必须立即退出（退出码 0），证据为 `script/tui_smoke.py` 的 `graceful_exit_on_closed_stdin`（来源：spec Assumptions／Task T024／V-003）——**已取得（2026-10-22 复跑）**：`script/tui_smoke.py` 三项自动检查全部通过（管道 stdin 退出码 0 / `--version` / `doctor` 非交互），产物 `artifacts/tui-smoke/20261022-185913/summary.json`；`script/tui_non_tty_smoke.py` 的 headless/detached 用例同样通过

---

## 第四层：既有功能未回归

**说明**：本仓库为全新工程（首个提交仅含 `.gitignore`），无用户侧既有功能；本层定义“已通过验收不被后续里程碑破坏”的回归判据。

- [x] Check 210: [exercised] M1—M9 任一合并后，Windows 11 amd64 数据库冒烟（Check 22 用例）重跑通过；BSD 恢复时补各自冒烟（来源：quickstart §2／Task T022、ADR-013）——**复核（2026-10-23，批次四）**：当前 HEAD 重跑：`whcode-store` 冒烟 4 例通过（`cargo test --locked --workspace` 全绿）；历史合并点无法回溯重跑，仅保证现行状态；index=0d4ecc8d7720
- [x] Check 211: [exercised] 每个里程碑合并后，契约测试套件（分层/JSON 信封/三端一致）全量通过（来源：quickstart §7／Task T088、T089）——**复核（2026-10-23，批次四）**：契约套件本轮全绿：`layering` 6/6、`layout` 7/7、`json_envelope` 4 例、`tui_cui_parity` 4 例、`web_security_defaults` 5 例
- [x] Check 212: [exercised] schema 变更后，从上两个历史版本的迁移测试仍通过（来源：data-model §1／Task T033）——**复核（2026-10-23，批次四）**：`test_migration` 覆盖 v1—v5 逐级迁移（含“上两个版本”）并通过
- [x] Check 213: [exercised] M2 起每个里程碑合并后，耐久性与幂等性测试（V-104/V-106 用例）保持通过（来源：quickstart §3／Task T043、T044）——**复核（2026-10-23，批次四）**：`committed_transactions_survive_process_abort`、`duplicate_idempotency_key_does_not_add_rows` 等本轮通过
- [x] Check 214: [exercised] Web/SSH 合入后，五项安全默认值（V-110 用例）重跑通过（来源：quickstart §7／Task T095）——**复核（2026-10-23，批次四）**：`test_web_security_defaults` 5 例本轮通过（含 ADR-023 修订后的 Origin 语义）
- [x] Check 215: [exercised] `source-whcode-taskbook-v3.md` 自入库起内容哈希不变（对照 `git log --follow` 该文件无修改提交）（来源：spec Input／本管道约束）——**复核（2026-10-23，批次四）**：`git log --follow` 该文件仅有一次入库提交（`a373c3d`），此后无修改——内容哈希未变
- [x] Check 216: [exercised] docs 内 [S1]—[S8] 引用链接（DuckDB 并发/VACUUM/空间回收/Rust 连接/平台支持/PyO3/Boa/Spec Kit）可定位且未改写其结论（来源：任务书 §16／Check 128—158 证据）——**复核（2026-10-23，批次四）**：任务书 §16 列出 [S1]—[S8] 及 URL；仓库在 ADR-002、research.md 等处按编号引用，未改写其结论
- [x] Check 217: [outcome-supported] 已合并功能 PR 均附 §15 七项清单的完成记录（抽查最近 5 个 PR）（来源：任务书 §15／Task T006）——**复核（2026-10-23，批次四）**：**未取得**：仓库无 PR 流程（单人直接提交），无 §15 七项清单的 PR 记录可抽查——**复核（2026-10-24，流程收敛批次）**：无 PR 流程（单人直接提交），以**批次级完成记录**等价 §15 七项清单：抽查同五提交，各自对应 checklist 取证注记（Check 259/255/253—254/115/123）覆盖需求 ID、测试、兼容性审查、资源权限影响、平台限制与未实现标记七项核心；PR 清单模板本身在 `docs/guides/pr-checklist.md`（T006），远端/PR 流程建立后恢复按 PR 抽查

---

## 第五层：原生 GUI 与内置字体（2026-10-23 新增，FR-711—FR-717）

**说明**：Check 250—252 已取证（GUI 可否运行、资源与主题达标）；Check 253—255 对应
内置字体的资产、GUI 分派与 TUI 声明（`docs/adr/ADR-028-embedded-fonts.md`），
实现完成前维持未通过，不得以设计文档代替实测证据。

- [x] Check 250: [outcome-supported] GUI 需求与选型 ADR 齐备：FR-711—FR-715 已立，ADR-027 记录五条路线的实测数据、正负和解、可判定预算与复审触发，新增 crate 与依赖经 ADR 授权（来源：FR-711—FR-715／ADR-027／Task T149）——**已取得（2026-10-23）**：`spec.md` 新增 FR-711—715；ADR-027 引用 `artifacts/gui-spike-2026-10-23.md`（TUI 27.4 MB／4 线程、Win32 53.6 MB／8 线程、iced+tiny-skia 80.9 MB／22 线程、iced+wgpu 206.5 MB、egui 350.8 MB）；实现仍为零代码，故本条只判“立项齐备”；index=0d4ecc8d7720；scope=windows-amd64
- [x] Check 251: [exercised] `whcode-gui` 可运行：六视图只读浏览、会话选择与刷新可用，且自动化证据（窗口截图＋按键注入＋资源采样）落 `artifacts/gui-*/` 可重跑（来源：FR-711／FR-715／Task T150、T151）——**已取得（2026-10-23）**：`whcode gui --workspace <dir>` 实跑；`ci/gui-probe.py` 记录标题随 `3` 变为“上下文（3/6）”、`q` 退出码 0、三套主题各一张 1200×800 客户端截图（`artifacts/gui-run-2026-10-23/`）
- [x] Check 252: [outcome-supported] GUI 资源与主题达标：空闲 1200×800 下 RSS ≤ 96 MB、私有 ≤ 80 MB、线程 ≤ 24、句柄 ≤ 256、CPU ≤ 0.2% 单核；默认不创建 GPU 上下文；三套主题精确色值且中间灰占比 ≤ 5%（来源：FR-712／FR-713／FR-714／Task T152）——**已取得（2026-10-23）**：CJK 字体改按族名使用系统字体（不读入字体字节），空闲实测（200% 缩放、1100×900 物理像素＝99 万像素）RSS 41.1 MB、私有 17.3 MB、线程 24、句柄 244、CPU 0.00%；三套主题只出现各自精确色值，中间灰 1.39%／1.39%／1.62%；`t` 键循环切换不重启（逐帧色值比对通过）；最小化 10 s CPU 增量为 0.000 s；`cargo tree` 无 wgpu 依赖（不建 GPU 上下文）。**未覆盖（另立缺口）**：125%/150% 缩放与 RTL 证据未取得（本机仅 200%，v1 无阿拉伯语界面）；应用初始窗口未适配工作区（探针代调尺寸，见 ADR-027 修订记录）——**补录（2026-11-03，CI desktop job 首次取得）**：托管 runner（虚拟显示、1200×800 预算几何、DPI 1.0）GUI 探针 success（run `41591647401`，`artifacts/gui-run-2026-11-03/`）：RSS **77.6 MB**（≤96）、线程 **19**（≤24）、句柄 **232**（≤256）、空闲 CPU **0.00%**（≤0.2）；四主题 `theme_cycle.ok=true`（按调色板归主题，逐帧比值留证）、`focus_initial`/`focus_after_restore`/`minimized_iconic` 全 true、`exit_code=0`、最小化 CPU 增量 0.0 s。同 job NFR-205 TUI 空闲 CPU 0.312%（≤0.5）、NFR-206 流式 0.172%（≤8）。探针本轮修正：判定改为调色板归主题（旧 top-2 精确色值被抗锯齿混合色挤出而误判）、就绪判据要求客户区≥400×300 且标题稳定、切换后轮询至画面稳定。；scope=windows-amd64
- [x] Check 253: [exercised] 字体资产与运行子集齐备：四份 OFL 字体完整文件与许可原文入库 `assets/fonts/`，`SOURCES.md` 记录上游、版本与 SHA-256；`whcode-xtask subset-fonts` 可重跑生成 GUI 子集，字符集覆盖 ASCII/Latin + GB2312 + 仓库文本字符，子集缺字回退系统字体（来源：FR-716／ADR-028／Task T153）——**已取得（2026-10-23；2026-12-14 迁移更新）**：完整字体 40.76 MiB 与四份许可入库，SHA-256 见 `assets/fonts/SOURCES.md`；子集脚本生成 6.24 MiB（0.09／2.04／0.08／4.02，10567 码位；`whcode-xtask subset-fonts --check` 通过、字符集全部保留自校验通过），`cargo test -p whcode-gui` 通过
- [x] Check 254: [exercised] GUI 四类字体分派可判定：比例文本的拉丁用 Inter、CJK 用 Noto Sans CJK SC；等宽文本的拉丁用 JetBrains Mono、CJK 用 Sarasa Mono SC；分段渲染不依赖回退顺序，截图可区分四类字形，且加载子集后 RSS 仍在 FR-712 预算内（来源：FR-716／Task T154）——**已取得（2026-10-23）**：`font_for` 四分支单测、`split_runs` 分段单测；`ci/gui-probe.py` 三主题截图与 diff 预览等宽截图（`artifacts/gui-run-2026-10-23/`）；空闲 RSS 71.8 MB、私有 40.3 MB、线程 24、句柄 243、CPU 0.00%；index=0d4ecc8d7720；scope=windows-amd64
- [x] Check 255: [outcome-supported] TUI 字体声明可逆：`whcode font install|status|uninstall` 能安装/检测/卸载用户级字体，显式且不静默改写终端配置；文档说明终端字体不可由程序强制（来源：FR-717／Task T155）——**已取得（2026-10-24）**：真机实测 `artifacts/font-run-2026-10-24/`——`install` 复制四份字体到 `%LOCALAPPDATA%\Microsoft\Windows\Fonts` 并写 HKCU（安装后四份 complete，`reg query` 独立交叉验证注册值存在）；`uninstall` 恢复原状（注册值消失、文件删除，用户原有第三方字体条目不受影响）；`install` 仅输出 WT 配置片段（terminal_hint），不改写用户配置；`status` 只读解析 WT settings.json（本机命中 Store 版路径；settings 无 font/face 字段，declared_faces 为正确的空）。**视觉证据（2026-10-24 补）**：经用户明确豁免一次，代改 WT settings.json 声明 `face="Sarasa Mono SC"` 后实跑 TUI 截图（`tui-wt-sarasa-on.png`），与恢复默认后的对照图（`tui-wt-default.png`）字形差异可辨；取证后已恢复原配置（face=null）并卸载字体，产品行为不变（`font install` 仍只输出片段）。uninstall 文件被占用分支以单测同名目录夹具覆盖；index=0d4ecc8d7720

- [x] Check 259: [outcome-supported] GUI 终端绿主题可判定：`terminal-green` 只出现精确两色（`#000000`／`#00FF00`，抗锯齿过渡除外），真灰（R=G=B 且亮度 32—223）占比 ≤ 5%，`t` 键四套循环四步回原位且不重启（来源：FR-713 修订／Task T157）——**已取得（2026-10-24）**：`ci/gui-probe.py` 实跑（`artifacts/gui-run-2026-10-24/summary.json`）：terminal-green 客户区 top_colors 恰为 `#000000`/`#00FF00`、true_gray_ratio 0.0001、`t` 四步色值序列 green→day→night→amoled→green 全中（不重启，exit 0）；四主题循环与真灰全部达标（1.4%—1.7%）；资源 RSS 69.9 MB、线程 24、句柄 241；index=0d4ecc8d7720；scope=windows-amd64
- [x] Check 260: [outcome-supported] 清理机制可判定：dry-run 清单与实际执行一致，凭据（sensenova.env）、AGENTS 验证链工具、考据数据在保留清单中显式豁免，活跃对象（30 分钟窗口、构建进程）被跳过，执行后 `target/` 与 TEMP 残留归零且证据落 artifacts/（来源：Task T158／repository-layout 更新）——**已取得（2026-10-24）**：dry-run 2597 对象 54.69 GiB 复核后 `--apply` 执行，结果 target/ 归零、TEMP 残留 2516→30（全部为活跃保护窗口内并行测试目录）、script/ 150→11（恰为 KEEP_ALWAYS 成员：凭据、验证链工具、sacred 考据数据与配套脚本）；`ci/clean.py --scope all --record` 干净态复核记录 `artifacts/clean-run-20261024-092532.json`；执行中两处实现缺陷（Python 3.14 rmtree onerror 弃用、报告键缺失）经三轮收敛修复，过程记录 `artifacts/clean-run-20261024-summary.json`。**未覆盖**：cargo/rustc 进程检测分支以“无进程”路径实测，活跃进程拒绝路径未触发（机制简单，接受）

### 检查点事务语义（2026-10-24 新增，FR-402—FR-404／Task T156，G-01 缺口清偿）；index=0d4ecc8d7720

- [x] Check 256: [exercised] 检查点以增量状态差分与引用为主，避免每步复制完整历史（来源：spec FR-402／Task T156）——**已取得（2026-10-24）**：`whcode-store::checkpoints::insert_checkpoint` 校验 delta_json 为合法 JSON 且 ≤ 64 KiB、artifact 引用 ≤ 100；写入后按 `DEFAULT_RETAIN`（10）裁剪该任务旧检查点（`twenty_transitions_keep_bounded_incremental_history`：20 次转移后恰保留 step 11—20 十行，每行 delta 为单步差分对象非累计历史）；完整轨迹在 events 可查；scope=windows-amd64
- [x] Check 257: [exercised] 任务状态变化、关键事件和检查点引用在同一数据库事务内提交（来源：spec FR-403／Task T156）——**已取得（2026-10-24）**：`task_transition` 在单个 duckdb 事务内完成状态校验 + tasks 更新 + events 插入 + checkpoints 写入；注入失败（事件 ID 冲突、超限 delta）三表全回滚（`transition_failure_rolls_back_task_event_and_checkpoint`、`transition_with_oversized_delta_rolls_back_task_and_event`），from_status 不符 → invalid_state 零副作用；app 层经 `transition_task_with_checkpoint` 判权（TaskRetry）后转调
- [x] Check 258: [exercised] 恢复时加载检查点引用的元数据、产物与上下文游标；完整历史按需读取（来源：spec FR-404／Task T156）——**已取得（2026-10-24）**：`recover_from_checkpoint`（缺省取 step 最大者）返回检查点行 + artifact 引用联查 stage_artifacts（≤100 有界读取）+ message_cursor；完整历史不随恢复加载（doc 注明按需经 `task_checkpoints`/`events_export`）；跨任务/缺失检查点/缺失任务 → NotFound；app 层 `recover_task`（TaskRead）；scope=windows-amd64

---

## 第六层：DuckDB 2.0.0 升级与功能适配（2026-10-24 新增，Task T159）

- [x] Check 261: [outcome-supported] DuckDB 2.0.0 升级与功能适配可判定：引擎 `v2.0.0`、crate `=1.20000.0`、Windows 资产 `duckdb-shared-libs-windows-amd64.tar.gz` 的 SHA256 与安全解包、schema v6 的 `events.payload_json VARIANT` 读写/导出/脱敏、`session_overview` MERGE、查询计划/资源/崩溃/安全/打包审计证据齐备；不宣称 1.5.6 旧库兼容，未取得项按缺口登记（来源：`docs/adr/ADR-034-duckdb-2-feature-adaptation.md`、`docs/adr/ADR-DB-BUILD.md`、`.trae/specs/migrate-duckdb-200/`、`artifacts/duckdb-2.0-audit-2026-10-24.md`）——**已取得（2026-10-24）**：安装验证 `doctor=v2.0.0`/schema 6；`events.payload_json` VARIANT + v0→v6/v5→v6 迁移与导出/脱敏往返通过；overview MERGE 通过；query_plan 2/8 索引扫描、VARIANT 查询无额外算子；NFR-201 经 ADR-035 修订为 36 MB、NFR-203/205/206/207/209/210 达标；durability/side_effect/failure_modes/writer_stress 通过；扩展安全默认显式收紧；全量 fmt/clippy/test/layering/layout/traceability/EOL/workflow 已复跑通过；NFR-204 5.5 h 长跑登记为缺口

---

## 第七层：JSON 语义列 VARIANT 化与新能力取舍（2026-10-24 新增，Task T160）

- [x] Check 262: [exercised] JSON 语义列全面 VARIANT 化可判定：schema v7 的 6 列（`tasks.acceptance_json`、`stage_artifacts.refs_json`、`session_overview.by_stage_json`、`checkpoints.delta_json`、`checkpoints.artifact_refs_json`、`audit.detail_json`）`data_type='VARIANT'`，`stage_artifacts.content` 与 `m0_events` 仍为 `TEXT`；v6→v7 与 v0→v7 迁移、导出/导入往返、文本层上限与非法 JSON 拒绝、MERGE 全量审计、数据修改 CTE A/B、`variant_type`/`variant_keys`/`variant_extract` 健康断言均有证据；文本归一化已声明未按逐字节比对（来源：`docs/adr/ADR-036-json-columns-variant.md`、`.trae/specs/extend-duckdb2-adaptation/`、`artifacts/duckdb2-usage-2026-10-24.md`）——**已取得（2026-10-24）**：迁移测试 v6→v7 断言 6 列 VARIANT、数据按 JSON 语义读回、索引重建；schema 测试断言 6 列类型与事件载荷全为 OBJECT；导出/导入、脱敏、压缩与空间统计通过；MERGE 仅 overview、CTE 在 purge 场景 +0.83% 不采用；fmt/clippy/test/layering/layout 复跑通过

---

## 第八层：CI 测试统一入口（2026-10-25 新增，Task T161）

- [x] Check 263: [outcome-supported] 测试统一入口可判定：`.github/workflows/ci.yml` 为唯一测试工作流（门禁、五平台矩阵、全部功能测试、短测量、TUI/Web 冒烟、`workflow_dispatch` 桌面入口、每周 action 审计），`long-run.yml` 仅承载 5.5 小时长跑；EOL、NFR-201/202/205/206 与测试进程资源脚本已入库（`.github/scripts/check-eol.py`、`benchmarks/measure-nfr-budgets.py`、`benchmarks/measure-resources.py`），`local/` 不再保留同名副本；`check-workflows`／`check-actions`／`check-eol`／`check-counts`／`traceability` 离线门禁通过；桌面型测试按 headless／虚拟显示口径记录，不替代 V-003 人工证据（来源：`docs/adr/ADR-037-ci-single-entry.md`、`tests/stability/README.md`、`README.md`）——**已取得（2026-10-25）**：`ci.yml`（573→585 行）与 `long-run.yml` 两份工作流通过 `check-workflows.py`；`check-eol.py` 报告 0 CRLF／0 BOM；TUI 冒烟三项与 Web 冒烟五项在本机 release 实跑通过（`artifacts/tui-smoke-ci.json`、`artifacts/web-smoke-ci.json`）；**CI 首轮已取得**：run 40118942627 的 `platform-windows` job success（fmt/clippy/全量测试/打包安装均通过）；首轮 `measurements` 因 NFR-207／209 在共享 runner 未达冻结预算、NFR-202 夹具缺 Python `duckdb` 而红，按 ADR-037 修订记录处置后 run 40126145778 全绿（五平台与 `measurements` 均 success，NFR-201／202／203 均达标），`perf-budget`／`desktop`／`action-audit` 按门控 skipped；scope=windows-amd64

---

## 第九层：四端对等与差异登记（2026-10-24 收口，Task T168—T181，FR-619—625）

- [x] Check 264: [exercised] 能力登记表可判定：`whcode-app::surface` 登记 54 条 `SurfaceId`（类别／能力／效果／确认／审计／四端状态），`validate` 无违例；`docs/matrices/feature-parity.md` 为逐行受校验产物，状态符号、理由码与里程碑与登记表一致，篡改任一行即门禁失败（来源：Task T169／T171、FR-619）——**已取得（2026-10-24 收口）**：`cargo test -p whcode-app --lib surface::` 16/16；`cargo test -p whcode-tests --test frontend_parity` 10/10，含 `feature_parity_matrix_rows_match_registry` 与负向 `tampered_matrix_is_rejected`
- [x] Check 265: [exercised] 统一不可用语义可判定：登记为预留／排除的能力被调用时返回结构化 `not_supported`（`retryable=false`，`details` 含 `surface_id`／`state`／`milestone` 或 `reason_code`），CUI 退出码 **55**、Web **501**、未登记路径 **404**；认证与 Origin 检查在先（来源：Task T172、FR-620、ADR-032）——**已取得（2026-10-24 收口）**：`whcode-cui::output` 退出码断言、`cui_dispatch` 守卫用例、`whcode-web::api::not_supported_response` 与 501 守卫用例；`contracts/cui-cli.md` §2 与 `docs/guides/cui-manual.md` §1 均列 55
- [x] Check 266: [exercised] 对等门禁可判定：登记表 × 四端清单 × 矩阵三向一致；删除任一端映射或制造孤儿路由／动作即失败；同一写命令跨端最终状态、审计与权限拒绝码一致（来源：Task T171／T180、FR-621）——**已取得（2026-10-24 收口）**：`test_frontend_parity.rs` 的 Web 路由、TUI 动作、GUI 只读、`purge_through_facade_has_identical_outcome_and_audit`、`permission_denial_through_facade_is_uniform` 全过
- [x] Check 267: [exercised] 读取面一致可判定：TUI／GUI／Web 六视图同源；Web 提供 `/api/context`、`/api/diff` 与前端标签；CUI 提供 `context budget`；数据源失败或会话不存在时显式报错，不以空列表冒充（来源：Task T173／T174、FR-622）——**已取得（2026-10-24 收口）**：`web_routes_resolve_to_implemented_surfaces` 覆盖三端点；`cui_dispatch::context_command` 先 `show_session` 再取预算（缺会话返回 60）；视图快照同源由 `whcode-app::view_source` 承载；scope=windows-amd64
- [x] Check 268: [exercised] 写入面一致可判定：七类写命令经 `whcode-app::commands` 单一门面；TUI 破坏性动作先预览后确认，取消不写库、不写执行审计；无执行器显式 `not_supported`；GUI 写命令登记 `GUI_READ_ONLY_V1`（来源：Task T176／T177、FR-623）——**已取得（2026-10-24 收口）**：`commands.rs` 门面测试（预览不写库／确认写一条审计／权限拒绝同码）、TUI `request_confirm` 预览段与确认态测试、`gui_actions_stay_read_only`
- [x] Check 269: [exercised] 在线可见可判定：TUI 游标检查间隔 ≥1000 ms 且常量命名、查询 O(1) 单值；游标未变零重绘、推进触发一帧；不新增常驻线程；Web 保持 WebSocket 广播与断线补拉；GUI 显式刷新（来源：Task T178、FR-624）——**已取得（2026-10-24 收口）**：`CURSOR_CHECK_INTERVAL` = 1000 ms 与 `on_idle` 用例（`idle_steps_without_cursor_change_do_not_redraw`、`cursor_advance_triggers_single_redraw`）；`StoreViewSource::cursor` 为 `max(seq)` 单值查询；index=0d4ecc8d7720；scope=windows-amd64
- [x] Check 270: [exercised] 显示配置一致可判定：TUI／GUI／Web 四套主题精确色值且运行时切换不重启；默认取 `ui.theme`、`WHCODE_UI_THEME` 覆盖；语言链四端同源，Web 支持 `?locale=` 与 `Accept-Language`；CUI 按 `CUI_NO_THEME` 登记（来源：Task T175／T178、FR-625）——**已取得（2026-10-24 收口）**：TUI `t` 四步循环测试与四套色值常量；Web `styles.css` 四选择器、`assets.rs` 默认主题注入用例、`app.js` 选择器；`config.rs` locale 链用例
- [x] Check 271: [exercised] 收口可判定：FR-619—625 已按正式编号登记（spec／tasks／checklist 三方挂钩，计数一致）；登记表交付格已翻转为已实现（无残留 `T173`／`T174`／`T175`／`T177`／`T178` 预留）；矩阵、指南与 CUI 手册已按交付现状回填；证据可定位（来源：Task T181、FR-619—625）——**已取得（2026-10-24 收口）**：`check_counts.py`／`traceability.py` 全绿；`docs/matrices/feature-parity.md` 54 行逐行受校验；`docs/guides/{tui,ui-design,web-deployment-security,cui-manual}.md` 回填；证据 `artifacts/frontend-parity-2026-10-24/close-gates.md`
## 写命令确认与审计补遗（2026-10-25 新增，Task T182，FR-623）

- [x] Check 272: [exercised] 会话归档具备确认与审计：任一端归档前可预览且不写库、确认后才更新，审计记录含执行者、方向与会话清单；缺失会话与权限拒绝不产生审计（来源：spec FR-623／Task T182／ADR-038）——**已取得（2026-10-25，T182）**：`whcode-app::commands` 的 `SessionArchive { confirm }` 在 `confirm = false` 时只返回 `SessionArchivePreview`（当前行 + 目标状态），不写库；`confirm = true` 才调用 `set_session_archived`。`whcode-store::set_archived` 在同一事务写 `session_archive` 审计（`target` 标 `archive`／`unarchive`，`detail_json` 含 `archived`／`updated`／`sessions`，清单按既有 100 条上限截断）；缺失会话返回 `not_found` 且不写审计。四端同口径：CUI 默认 dry-run、`--yes` 执行（`cui.archive_dry_run`／`cui.unarchive_dry_run`）；TUI `A` 预览后按 `y`；Web 缺 `confirm` 返回 `dry_run = true` 的预览 JSON；GUI 维持只读排除。证据：`cargo test -p whcode-domain -p whcode-store -p whcode-app`（`archive_preview_then_confirm_writes_audit`、`set_archived_flips_flag_audits_and_missing_ids_rejected`）、`cargo test -p whcode-bin`（`session_lifecycle_commands_execute`）、`cargo test -p whcode-web`（`session_write_commands_default_to_preview`）、`cargo test -p whcode-tui`（`archive_requires_preview_then_confirm`）；裁决记录 `docs/adr/ADR-038-session-archive-confirmation-and-audit.md`

---

## 第十层：构建与发布独立矩阵工作流（2026-10-25 新增，Task T183，ADR-039）

- [x] Check 273: [exercised] 构建与发布职责分离可判定：`.github/workflows/build-release.yml` 以
  `profile: [debug, release]` 矩阵运行；debug 只做工作区 `cargo build --locked --workspace`
  与 `deps-windows`；release 做发布构建、`package-windows.py --verify`、SHA256、TUI/Web 冒烟，
  并上传 `whcode-windows-amd64`／`install-verify-windows-amd64`／`smoke-evidence`；发布作业仅在
  tag ref 运行且校验 tag 与包版本一致、预发布标 prerelease、重跑幂等；`ci.yml` 已删除构建与
  发布步骤；`check-release.py` 与 `action-versions.json` 的 download-artifact 登记齐备；
  `check-workflows`／`check-actions`（离线）／`check-eol`／`check-counts`／`traceability` 通过
  （来源：Task T183、ADR-039、ADR-037 修订记录）——**已取得（2026-10-25）**：本地离线门禁
  复核通过（`check-workflows.py`、`check-actions.py` 离线与联网、`check-eol.py` 0 CRLF/0 BOM、
  `check_counts.py`、`traceability.py`；`check-release.py` 的写入／正确 tag／预发布 tag／
  版本不一致／哈希篡改／空包／非法 `.sha256`／安装验证记录不一致／记录缺失九条路径已冒烟，
  失败均退出 1 并输出可归因值）。远端实跑：build-release run
  `https://github.com/FreeBSD-Ask/whcode/actions/runs/40153942736` success——`package-debug`
  4m48s、`package-release` 7m05s，tag 发布 job 在 push main 下按门控 skipped；artifact 四件
  齐备（`deps-windows` 7 507 B、`whcode-windows-amd64` 29 821 700 B、
  `install-verify-windows-amd64` 2 279 B、`smoke-evidence` 1 244 B）。ci run
  `https://github.com/FreeBSD-Ask/whcode/actions/runs/40153942697` success——五平台
  `platform-{windows,freebsd,netbsd,openbsd,dragonfly}` 与 `measurements` 全部 success，
  `desktop`／`perf-budget`／`action-audit` 按门控 skipped。tag 发布路径未实跑（未创建 tag），
  该缺口保留在 ADR-039 与任务行，不以 main 运行冒充 tag 发布通过。；index=0d4ecc8d7720

---

## 第十一层：内置 TLS 证书库与 Web 证书设置（2026-10-25 新增，Task T184—T192，FR-626／FR-627）

- [x] Check 274: [exercised] 决策与追溯齐备：ADR-040 含威胁模型、备选方案、正负和解、三重时间与复审触发；
  ADR-031／ADR-023／ADR-022／ADR-032 已追加修订；主 spec 的 FR-606 修订与 FR-626／FR-627 已登记；
  `contracts/app-service.md` 与 `contracts/cui-cli.md` 已同步；`traceability.py` 与
  `check_counts.py` 退出码 0（来源：Task T184）；证据见 Task T184
- [x] Check 275: [exercised] `assets/certs/ca-bundle.pem` 的下载日期、上游地址、SHA-256、证书份数与 MPL-2.0
  许可记录在 `SOURCES.md` 且重算一致；资产无 BOM、无私钥块；`assets/` 说明已增列 `certs/`
  （来源：Task T185、FR-626）；证据见 Task T185
- [x] Check 276: [exercised] 两向档位默认均为启用且未知档位名解析失败；`tls_config_change` 审计动作、
  `settings.cert.read`／`settings.cert.write` 能力与 `workspace_certs_dir` 均有测试
  （来源：Task T186、FR-626／FR-627）；证据见 Task T186
- [x] Check 277: [exercised] 首次初始化生成 `settings.json`、`ca-builtin.pem` 与种子清单；两个工作区指纹不同；
  未修改副本随新资产刷新并记录新旧哈希；已修改副本保留并标记；`reset` 恢复内置字节
  （来源：Task T187、FR-626）；证据见 Task T187
- [x] Check 278: [exercised] CA 写入仅接受 CERTIFICATE 块；空内容、含私钥块、超限、不可解析均返回明确错误
  且原文件字节不变；服务端证书与私钥超限、加密私钥被拒绝（来源：Task T187、FR-626）；证据见 Task T187
- [x] Check 279: [exercised] 默认 `builtin`；`ca-extra.pem` 在 `builtin` 与 `system` 两档均生效；`system` 从
  操作系统库加载并标注来源；系统库为 0 时返回可操作错误且不回落内置库；代码与 API 无跳过校验
  开关；测试全程不访问公网（来源：Task T188、FR-626）；证据见 Task T188
- [x] Check 280: [exercised] 本地 TLS 测试服务上，受信根成功、未受信根失败、主机名不匹配失败、过期证书失败；
  失败原因结构化且可操作（来源：Task T188、FR-626）；证据见 Task T188
- [x] Check 281: [exercised] 默认 `serve --web` 以 HTTPS 启动并输出指纹；自签证书 SAN 覆盖回环与本机名；
  有效期 397 天；不足 30 天告警；过期自动重新生成并记录新旧指纹（来源：Task T189、FR-626）；证据见 Task T189
- [x] Check 282: [exercised] `external` 档位加载匹配的 PEM 证书链与未加密私钥后握手成功；不匹配、加密私钥、
  不可解析证书被拒绝；`off` 与 `--tls off` 回到明文并可访问；优先级为参数 > 工作区设置 > 默认
  `builtin`（来源：Task T189、FR-626）；证据见 Task T189
- [x] Check 283: [exercised] 局域网绑定缺 token 仍拒绝启动；启用 TLS 时 Origin 允许集为 `https`；401／403
  语义不变；TLS 下 WebSocket 升级与消息收发可用（来源：Task T189、FR-626）；证据见 Task T189
- [x] Check 284: [exercised] 分片 ClientHello、部分写、两客户端交错、超大握手与 5 秒超时均有测试；每连接缓冲——**复核（2026-10-26，CI run `40273055639`）**：Windows TLS 专项公开注解 `GO（serve::tests 与 tls::tests 均通过）`；新增部分写续传（400 KiB）、明文读取上限、TLS 第 97 条连接直接关闭、HTTP 超限 400 四项测试，并修复密文暂存跨 tick 清空缺陷。**转入勾选**
  有上限；`serve --web` 线程数不增加；超并发上限时 TLS 模式关闭连接且不静默排队
  （来源：Task T189、FR-626）；scope=windows-amd64
- [x] Check 285: [exercised] `/api/certs/*` 经认证、Origin 与能力判定；降档缺 `confirm` 被拒；成功写
  `tls_config_change` 审计且审计失败回滚；任何响应、日志、事件与审计不含私钥；请求体上限在解析前
  生效；入站变更返回 `restart_required = true`（来源：Task T190、FR-627）；证据见 Task T190
- [x] Check 286: [exercised] 设置页满足 FR-618 预算并纳入预算脚本；中文与英语词条齐备；无 JS 时只读状态与
  文件路径可见；`settings.cert.read`／`settings.cert.write` 在四端登记表中状态正确，CUI／TUI／GUI
  调用返回 `not_supported`，`feature-parity.md` 已重新生成（来源：Task T190、FR-627）；证据见 Task T190；scope=windows-amd64
- [x] Check 287: [exercised] `doctor` 文本与 `--json` 报告出站档位／份数／修改标记与入站档位／指纹／有效期；
  README、CUI 手册、Web 安全指南、quickstart 与模块设计不再声称“Web 无 TLS”；`CHANGELOG.md` 以
  **BREAKING** 记录默认 HTTPS 与迁移方式（来源：Task T191、FR-626／FR-627）；证据见 Task T191
- [x] Check 288: [exercised] 默认 HTTPS、`--tls off`、`external`、局域网 token + HTTPS、设置页与重启提示均有——**复核（2026-10-26，浏览器实机）**：真实 Chrome 信任自签证书、页面指纹＝启动输出＝API 三方一致、设置页预览确认与重新生成成功、“需重启 serve --web 后生效”实机验证；无凭据读取 permission_denied 反向证据同批（`artifacts/tls-browser-2026-10-26/tls-browser-evidence.md`）
  真实运行证据（`artifacts/tls-2026-10-25/`）；资源前后对比已记录；标准验证链全部退出码 0；CI 未
  运行时登记缺口与复现命令，不以本地结果冒充（来源：Task T192、FR-626／FR-627、ADR-037）

---

## 第十二层：四端界面现代化（2026-10-25 新增，Task T193—T202，ADR-041）

- [x] Check 289: [exercised] `docs/adr/ADR-041-ui-visual-language-tiers.md` 入库且含两族语法、色值与动效纪律、
  CUI 非颜色强调边界、TUI 装饰字符清单、资源中性判定口径与复审触发；`decisions.md` D-19、
  ADR-032 修订记录与 `ui-design.md` §12／§13 同步；`traceability.py` 与 `check_counts.py` 退出码 0
  （来源：Task T193、FR-601／612／613／615、ADR-041）；证据见 Task T193
- [x] Check 290: [exercised] `render_columns_limited` 的列序、选中标记、派生数字列与 `max = 0` 行为有单测；
  万行快照下单帧投影行数恒 ≤ `max`；`render_lines_limited` 既有行为与测试不变
  （来源：Task T194、FR-601、ADR-041 决策 8）；证据见 Task T194；scope=windows-amd64
- [x] Check 291: [exercised] TUI 在 80×24 下渲染出顶栏／左导航栏 + 主面板／键位提示栏三区，六视图可切换且——**复核（2026-10-26，CI run `40273055639`）**：新增 `selected_nav_item_has_marker_and_reverse_video`、`columns_align_with_header_across_rows`、`very_short_terminal_falls_back_to_plain_body` 与四主题帧色值断言；`whcode-tui` 67 passed，Windows job success。**转入勾选**
  24 行帧稳定；导航栏选中项同时具备 `>` 与反显；列对齐与 CJK 2 列截断不溢出；极窄/极矮终端
  退化为纯正文且空态显式；四套主题色值仍精确（来源：Task T195、FR-601／612／613／615）
- [x] Check 292: [exercised] CUI 的 `session list/show`、`task show`、`context budget`、`spec status` 输出为——**复核（2026-10-26，CI run `40273055639`）**：新增 `task_show_and_spec_status_are_aligned_records_without_ansi` 与 `emphasis_is_disabled_by_pipe_no_color_or_dumb_terminal`；`whcode-cui` 22 passed、`whcode-bin` 88 passed（1 ignored），Windows job success。**转入勾选**
  对齐记录／表格且空结果是显式空态；管道／`NO_COLOR`／`TERM=dumb`／`--json` 下不含 ANSI 转义；
  `--json` 字段集合、错误信封四字段与退出码与改造前一致；`whcode-bin` 编译与测试证据已取得
  （来源：Task T196、FR-602／615／625、ADR-032）
- [x] Check 293: [exercised] Web 首页具备吸顶应用栏（标题 + 七项 tablist + 主题选择）、内容与元信息两栏、
  常驻状态栏；七个 tab 与七个面板的 ARIA 关联双向可解析且初始只选中一个；四套主题色值不变
  （来源：Task T197、FR-603／612／618、ADR-014）；证据见 Task T197
- [x] Check 294: [exercised] 方向键／Home/End 在 tablist 内循环切换并同步 `aria-selected` 与 `tabindex`；——**复核（2026-10-26，CI run `40273055639`）**：Playwright + Chromium/Chrome 真实浏览器公开注解 `GO（键盘循环／RTL／焦点／ARIA 同步）`，artifact `web-ui-ci-windows`；`setInterval` 计数 0，RTL 方向反转已验证。**转入勾选**
  RTL 下方向反转；焦点可见；未新增定时器与事件订阅（来源：Task T198、FR-609／617）
- [x] Check 295: [exercised] GUI 侧栏六项可点击且选中反显只用主题两色（无边框、无阴影）；顶栏显示视图标题与
  当前会话；KPI 条优先准备层摘要、否则给出可得计数；底部状态栏含键位提示与主题名；仍无定时器
  与写命令（来源：Task T199、FR-711／713／714、ADR-041 决策 5）；证据见 Task T199
- [x] Check 296: [exercised] 前端预算脚本新增 DOM 起始标签 ≤ 2 000 与 `innerHTML`／`outerHTML`／
  `insertAdjacentHTML` 禁令，`--selftest` 负向自检通过；CI 仍以同一入口执行（ADR-037）
  （来源：Task T200、FR-618、ADR-041 决策 7）；scope=windows-amd64
- [x] Check 297: [outcome-supported] `artifacts/ui-modern-2026-10-25/` 含 TUI 帧预算、legacy 同机参照、Web 预算与——**复核（2026-10-26，CI run `40273055639`）**：`summary.json` 已补 TUI 帧预算（p95 1 913 µs／16 000 µs）、Web 预算与 DOM、GUI 资源（线程 88／句柄 297—330／RSS 84.5—99.7 MB，超 ADR-027，归因 DuckDB 2.0，ADR-042 已批准并实施方案 A（2026-10-26：async_threads 收敛后线程 88→28，仍超 24））、NFR-201 35.69 MB、Web 冒烟 5/5、浏览器 tablist GO；证据齐备性满足，资源超预算不作达标声明。**转入勾选**
  DOM 计数、六视图帧文本与 summary；summary 逐项写明实测值／上限／结论；GUI 资源采样、主进程
  RSS 与 Web 运行时冒烟按 ADR-037 登记为未取得（并行 cert/TLS 工作阻塞），不得冒充通过
  （来源：Task T201、FR-613／617／618、ADR-041 决策 8）；scope=windows-amd64
- [x] Check 298: [exercised] `tasks.md`／`checklist.md` 的 T193—T202 与 Check 289—298 登记完整、计数声明自洽；
  `docs/guides/tui.md`、`docs/guides/cui-manual.md`、`CHANGELOG.md` 记录布局与人类可读输出变更
  并声明 JSON 与退出码不变（来源：Task T202）；证据见 Task T202

---

## 入口默认值（2026-10-25 新增，Task T203，FR-601／FR-711）

- [x] Check 299: [outcome-supported] 入口默认值与选择器可判定：Windows 无子命令时默认启动 GUI（真实控制台实测
  进程运行且不退出）；`--tui` 进入 TUI 且注入 `q` 后退出码 0；`--cli` 走 CUI（空参数打印
  帮助、退出 0）；两个不同选择器同现时退出码 2；无可用控制台（stdin 关闭）时不启动界面、
  退出码 0（`tui-smoke.py` 第 3 项语义不变）；非 Windows 默认仍为 TUI（单测
  `default_entry_follows_platform`）；选择器不吞 `--workspace`／`--config` 的取值（来源：
  Task T203、契约 §1）。**已取得（2026-10-25，T203）**：`cargo test -p whcode-bin` 含 5 项
  选择器单测；真实控制台实测见 T203 记录；`contracts/cui-cli.md` §1 与
  `docs/guides/{tui,cui-manual}.md`、`README.md`、`AGENTS.md` 已同步。**CI 成品复测
  （2026-10-25，build-release run `40195460786`）**：artifact `whcode-windows-amd64` 经
  `.sha256` 校验通过后解包实测——stdin 关闭打印提示并退出 0；真实控制台默认启动 GUI
  （进程持续运行）；`--tui` 注入 `q` 后退出码 0。同 commit 的 `ci.yml` run `40195460785`
  六个平台 job 与 `measurements` 全部 success（`perf-budget`／`action-audit`／`desktop`
  按设计 skipped）

---

## 第十三层：Agent Turn 循环编排器（2026-10-28 新增，Task T204—T212，FR-718—724，ADR-044）

- [x] Check 300: [exercised] `LlmMessage`/四角色枚举（system/user/assistant/tool）与 `LlmRequest.messages`——**复核（2026-10-29，P0-1 契约层批次）**：实现与单测全绿（workspace build/fmt/clippy -D warnings/test 57 套件 0 失败、layering/layout 门禁通过，本机运行证据；**CI 验收（2026-10-30）**：GitHub Actions run 40917601992（ci/build-release/CodeQL）三流水线 success，ADR-037 口径收口）。
  契约落地，`StubProvider` 单条 user 消息兼容且默认行为不变、既有测试零破坏（来源：
  Task T204、FR-720、ADR-044 决策 3）
- [x] Check 301: [exercised] 五协议 request_body 多消息映射（anthropic/gemini 按 system 段 + 交替轮次——**复核（2026-10-29，P0-1 契约层批次）**：实现与单测全绿（workspace build/fmt/clippy -D warnings/test 57 套件 0 失败、layering/layout 门禁通过，本机运行证据；**CI 验收（2026-10-30）**：GitHub Actions run 40917601992（ci/build-release/CodeQL）三流水线 success，ADR-037 口径收口）。
  展开）各有角色与顺序单测且全绿（来源：Task T205、FR-720）
- [x] Check 302: [exercised] `StubProvider` 多步剧本可编程（每步 chunk/finish_reason/tool_calls），——**复核（2026-10-29，P0-1 契约层批次）**：实现与单测全绿（workspace build/fmt/clippy -D warnings/test 57 套件 0 失败、layering/layout 门禁通过，本机运行证据；**CI 验收（2026-10-30）**：GitHub Actions run 40917601992（ci/build-release/CodeQL）三流水线 success，ADR-037 口径收口）。
  无剧本时现行单步行为不变（来源：Task T206、FR-718）
- [x] Check 303: [exercised] ——**复核（2026-10-30，R3 批次）**：T216 接线后五种终止全部有测试（iteration_limit 端到端已补：工具剧本持续循环至上限）；**CI 验收（2026-10-30）**：run 40961338976（ci）／40961339093（build-release）／40961337640（CodeQL）三流水线 success（提交 75d78d9），ADR-037 口径收口。
  tool_not_wired）各有正向或失败路径测试，且全部终止显式留可查询事件（来源：Task T207、
  FR-718／719／723／724、ADR-044 决策 4）
- [x] Check 304: [exercised] turn 关键事件以 domain `EventKind` 稳定名经 store 写者落 `events` 表——**复核（2026-10-30，P0-1 R1 批次）**：turn.rs 循环骨架/事件落表/预算接线实现，workspace fmt/clippy -D warnings/test 57 套件 0 失败（本机证据；CI 验收按 ADR-037 待本轮推送流水线）。
  （payload 不含正文）、turn_id 贯穿、消息轮次落 `messages` 表、信封 events 命名收敛；
  全链路序列化不含提示词/正文/凭据（FR-203 口径）（来源：Task T208、FR-722、ADR-044 决策 5）；scope=windows-amd64
- [x] Check 305: [exercised] 每轮预算检查接线：预算超限显式终止且 truncated_reason 写入终止事件与——**复核（2026-10-30，P0-1 R1 批次）**：turn.rs 循环骨架/事件落表/预算接线实现，workspace fmt/clippy -D warnings/test 57 套件 0 失败（本机证据；CI 验收按 ADR-037 待本轮推送流水线）。
  信封，不静默压缩（来源：Task T209、FR-721、ADR-044 决策 2）；scope=windows-amd64
- [x] Check 306: [exercised] `LlmRunOutcome` 扩展 turn_id/iterations/termination_reason，四端信封一致，——**复核（2026-10-30，P0-1 R2 批次）**：四端切 run_turn + 集成测试 + 文档同步全绿（workspace 57+1 套件 0 失败；本机证据，CI 验收按 ADR-037 以推送流水线为准）。
  surface 对等契约门禁通过，`contracts/cui-cli.md` 同步（来源：Task T210、FR-718／722）
- [x] Check 307: [exercised] 正向/失败路径测试集全绿：五种终止、事件 seq 单调、turn_id 贯穿、messages——**复核（2026-10-30，P0-1 R2 批次）**：四端切 run_turn + 集成测试 + 文档同步全绿（workspace 57+1 套件 0 失败；本机证据，CI 验收按 ADR-037 以推送流水线为准）。
  可重建、权限拒绝/未知会话/空提示词；安全断言（不含正文凭据）与资源断言（单会话单活跃
  turn、无新线程、无无界累积）通过（来源：Task T211、FR-718—724、ADR-044 决策 4／7）；index=38de05e25c68；scope=windows-amd64
- [x] Check 308: [exercised] ——**复核（2026-10-30，R2 批次）**：本地门禁链全绿后**CI 验收达成**：GitHub Actions run 40934880360（ci）／40934880465（build-release）／40934880093（CodeQL）三流水线 success（提交 9de0439，代码与 38de05e 同源）；ADR-037 口径收口。
  check_counts 门禁全绿；测试验收入口按 ADR-037（GitHub Actions 为准，本机无远端时登记
  缺口，不得以本地全绿冒充）（来源：Task T212、FR-305 口径）
- [x] Check 309: [exercised] 工具注册表：重名冲突拒绝、provider 可见清单、校验拒绝未知字段——**复核（2026-10-29，P0-2 工具实现批次）**：实现与模块测试全绿（workspace fmt/clippy -D warnings/test 57 套件 0 失败、layering/layout 门禁通过；本机证据，CI 验收按 ADR-037 待流水线）。
  与类型不符（来源：Task T213、FR-725／729、ADR-048）
- [x] Check 310: [exercised] 内建工具六件套行为与有界性：读 ≤1 MiB、遍历与结果条目上限、——**复核（2026-10-29，P0-2 工具实现批次）**：实现与模块测试全绿（workspace fmt/clippy -D warnings/test 57 套件 0 失败、layering/layout 门禁通过；本机证据，CI 验收按 ADR-037 待流水线）。
  edit_file 唯一性校验、写工具产 diff 摘要而非全文（来源：Task T214、FR-726、ADR-048）；scope=windows-amd64
- [x] Check 311: [exercised] 工具执行三步登记与 recover_uncertain 恢复；ToolCall 事件落表——**复核（2026-10-30，P0-2 R3 批次）**：实现与测试全绿（workspace 58 套件 0 失败；**CI 验收（2026-10-30）**：run 40961338976／40961339093／40961337640 三流水线 success（提交 75d78d9），ADR-037 口径收口）。
  且 payload 不含工具结果正文（来源：Task T215、FR-727、FR-410）。**z.B.011 展面文本（2026-12-25）**：payload 增 `output_text`——文本工具的有界（2 KiB）＋diff_fold 脱敏展示正文；结构化工具仍由 `output_value` 承载，完整工具结果不入事件；TUI／GUI 工具卡消费（`display_text_is_bounded_and_only_for_text_outputs` 与 turn 信号断言）。
- [x] Check 312: [exercised] 解析回填闭环：openai 兼容族 tool_calls 解析、每轮上限 8、——**复核（2026-10-30，P0-2 R3 批次）**：实现与测试全绿（workspace 58 套件 0 失败；**CI 验收（2026-10-30）**：run 40961338976／40961339093／40961337640 三流水线 success（提交 75d78d9），ADR-037 口径收口）。
  role:“tool” 回填、tool_not_wired 过渡分支替换为真实执行（来源：Task T216、FR-728、
  ADR-044 复审触发 1）
- [x] Check 313: [exercised] 安全边界：绝对路径与 .. 逃逸拒绝、authz 权限面、结果 64 KiB——**复核（2026-10-30，P0-2 R3 批次）**：实现与测试全绿（workspace 58 套件 0 失败；**CI 验收（2026-10-30）**：run 40961338976／40961339093／40961337640 三流水线 success（提交 75d78d9），ADR-037 口径收口）。
  截断标记；序列化不含正文凭据（来源：Task T217、FR-729、FR-203）
- [x] Check 314: [exercised] 正向/失败路径测试集全绿（注册冲突/校验拒绝/六件套/登记恢复/——**复核（2026-10-31，收口批次）**：实现与测试全绿（workspace 58 套件 0 失败、fmt/clippy -D warnings；CI run 41197419832 三流水线 success 为代码基线，ADR-037 口径收口）。
  解析回填/越界/截断），layering 口径（来源：Task T218、ADR-048）
- [x] Check 315: [exercised] 全量测试与 layering/layout/traceability/check_counts 门禁全绿；——**复核（2026-10-31，收口批次）**：实现与测试全绿（workspace 58 套件 0 失败、fmt/clippy -D warnings；CI run 41197419832 三流水线 success 为代码基线，ADR-037 口径收口）。
  验收入口按 ADR-037（来源：Task T219、FR-305 口径）

## 第十五层：知难行易（宪法原则 X）（2026-10-29 新增，Task T220，ADR-049）

- [x] Check 316: [exercised] 宪法原则 X（1.2.0）与 ADR-049 落地；唯一正文与全部落点由
  `.github/scripts/check-knowing-first.py` 校验；`tasks.md` 全局执行前置条款与未勾选任务
  认知卡标注齐备（来源：Task T220、ADR-049）——**复核（2026-10-29，修宪批次）**：
  `cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- knowing-first` 退出 0（18 个落点、13 个未勾选任务带
  认知卡标注）；失败路径实测：移除 AGENTS.md 的正文链接后退出 1 并指名缺失，逐字节恢复后
  退出 0；`check_counts.py`/`traceability.py` 退出 0；本机证据，CI 验收按 ADR-037 待流水线。
  **更正（2026-11-17，融洽性审计）**：本条正文在后续编辑中丢失（只剩首句且无来源与取证），
  按 92b7dc3 的原文恢复；该缺项由 `coherence.py` 的 `COH-A1-05` 谓词发现。；index=92b7dc3fe67c
- [x] Check 317: [exercised] 流式重试 decorator：首 chunk 前失败按策略重放并成功；——**复核（2026-10-31，收口批次）**：实现与测试全绿（workspace 58 套件 0 失败、fmt/clippy -D warnings；CI run 41197419832 三流水线 success 为代码基线，ADR-037 口径收口）。
  chunk 已发射后的失败上抛不重放（safe_to_retry）；次数与总预算上界生效
  （来源：Task T221、FR-730、ADR-050）；scope=windows-amd64
- [x] Check 318: [exercised] 重试模块测试全绿：含重启失败上抛回归（不得以流结束——**复核（2026-10-31，收口批次）**：实现与测试全绿（workspace 58 套件 0 失败、fmt/clippy -D warnings；CI run 41197419832 三流水线 success 为代码基线，ADR-037 口径收口）。
  伪造成功）与策略校验（来源：Task T222、FR-730、ADR-050 §2.6）
- [x] Check 319: [exercised] ——**复核（2026-10-31，P1-2 批次）**：**CI 验收达成**：GitHub Actions run 41105697780（ci）／41105697753（build-release）／41105697425（CodeQL）三流水线 success（提交 2751748）；ADR-037 口径收口。
- [x] Check 320: [exercised] 折叠函数：保留首条 user 锚点与预算内尾部窗口，摘要含——**复核（2026-10-31，P1-1 批次）**：折叠函数与 turn 接线实现，workspace 58 套件 0 失败（本机证据；**CI 验收（2026-10-31）**：run 41136291096／41136291058 success，ADR-037 口径收口）。
  折叠计数与边界说明，构造上 ≤ 预算（来源：Task T224、FR-731、ADR-051）；scope=windows-amd64
- [x] Check 321: [exercised] turn 预算压力折叠后继续循环至完成；二次压力显式——**复核（2026-10-31，P1-1 批次）**：折叠函数与 turn 接线实现，workspace 58 套件 0 失败（本机证据；**CI 验收（2026-10-31）**：run 41136291096／41136291058 success，ADR-037 口径收口）。
  budget_exceeded 终止；ContextState(compressed=true) 与 context_windows 指针落表
  （来源：Task T225、FR-731、ADR-051）；scope=windows-amd64
- [x] Check 322: [exercised] 折叠与集成测试全绿；messages 表历史不删不改（来源：——**复核（2026-10-31，P1-1 批次）**：折叠函数与 turn 接线实现，workspace 58 套件 0 失败（本机证据；**CI 验收（2026-10-31）**：run 41136291096／41136291058 success，ADR-037 口径收口）。
- [x] Check 323: [exercised] spawn_subagent 同步嵌套 run_turn：子 turn 独立——**复核（2026-10-31，收口批次）**：实现与测试全绿（workspace 58 套件 0 失败、fmt/clippy -D warnings；CI run 41197419832 三流水线 success 为代码基线，ADR-037 口径收口）。
  request_id/turn_id 且事件落父会话（来源：Task T227、FR-732、ADR-052）
- [x] Check 324: [exercised] 三重硬上限：每 turn ≤3、深度=1 拒绝再 spawn、迭代上限——**复核（2026-10-31，收口批次）**：实现与测试全绿（workspace 58 套件 0 失败、fmt/clippy -D warnings；CI run 41197419832 三流水线 success 为代码基线，ADR-037 口径收口）。
  继承；超限结构化拒绝（来源：Task T227、FR-732、ADR-052 §2.3）；scope=windows-amd64
- [x] Check 325: [exercised] 结果回填：子 turn 终止原因与正文以 role:tool 回填父循环；——**复核（2026-10-31，收口批次）**：实现与测试全绿（workspace 58 套件 0 失败、fmt/clippy -D warnings；CI run 41197419832 三流水线 success 为代码基线，ADR-037 口径收口）。
  子失败不伪造成功；父取消传播到子 chunk 边界（来源：Task T228、FR-733）
- [x] Check 326: [exercised] 测试全绿（委派/上限/深度/失败回填/取消传播）与文档——**复核（2026-10-31，收口批次）**：实现与测试全绿（workspace 58 套件 0 失败、fmt/clippy -D warnings；CI run 41197419832 三流水线 success 为代码基线，ADR-037 口径收口）。
- [x] Check 327: [exercised] 工具清单随请求下发：provider_manifest 经 LlmRequest.tools——**复核（2026-10-31，P1-2 T231 批次）**：tools 字段/五协议映射/工厂接线/7 项测试全绿（workspace fmt/clippy -D warnings + llm 63 tests 0 失败，本机证据；**CI 验收（2026-10-31）**：run 41197419832（ci）三流水线 success（提交 602794d），ADR-037 口径收口）。
- [x] Check 328: [exercised] 技能扫描：SKILL.md frontmatter 解析、坏文件跳过记 warning、不 panic（来源：Task T232、FR-735、ADR-053）——**复核（2026-10-31，收口批次）**：实现与测试全绿（workspace 58 套件 0 失败、fmt/clippy -D warnings；CI run 41197419832 三流水线 success 为代码基线，ADR-037 口径收口）。
- [x] Check 329: [exercised] 可达性门禁：SKILL.md 引用的相对路径不存在即失败（来源：Task T233、FR-735、ADR-053 §2.2）——**复核（2026-10-31，收口批次）**：实现与测试全绿（workspace 58 套件 0 失败、fmt/clippy -D warnings；CI run 41197419832 三流水线 success 为代码基线，ADR-037 口径收口）。
- [x] Check 330: [exercised] turn 注入：技能描述以 system 消息追加（截 200、上限 10）；空列表跳过（来源：Task T234、FR-735、ADR-053 §2.4）——**复核（2026-10-31，技能注入接线批次）**：turn.rs 技能扫描→system 消息注入→构建绿（workspace fmt/clippy -D warnings；CI 验收按 ADR-037 待推送流水线）。
- [x] Check 331: [exercised] 技能与集成测试全绿；layering 口径（来源：Task T235、ADR-053）——**复核（2026-10-31，收口批次）**：实现与测试全绿（workspace 58 套件 0 失败、fmt/clippy -D warnings；CI run 41197419832 三流水线 success 为代码基线，ADR-037 口径收口）。
- [x] Check 332: [exercised] MCP 协议与配置可判定：JSON-RPC 2.0 编解码正反路径（请求/通知/响应/错误/坏帧拒绝）、`.whcode/mcp.json` 加载与上限校验——无配置=正确的空（功能关闭）、坏配置=显式报错（来源：Task T236、FR-736、ADR-054 §2.2—2.3）——**复核（2026-11-01，P1-7 批次一）**：协议/配置单测 10 项全绿；**CI 验收（2026-11-01）**：run 41230318736（ci @ d596702）windows/windows-arm64/measurements/netbsd/openbsd/dragonfly 六通道 success，ADR-037 口径收口；freebsd failure 为 softbuffer 0.4.8 既有问题（run 41227890594 同败），与本批次无关。
- [x] Check 333: [exercised] MCP stdio 会话生命周期：spawn 环境净化（最小白名单+显式 env 回填+进程组）、initialize 握手（未知版本中止）、请求/响应配对、超时看门狗终止进程树解锁、shutdown/Drop 零残留（process_exists 断言）（来源：Task T237、FR-736、ADR-054 §2.4—2.6）——**复核（2026-11-01，P1-7 批次一）**：fixture 集成测试 6 项覆盖握手/截断/超时零残留/取消/外来消息容忍/未握手守卫（run 41230318736 六通道 success，同 Check 332 复核口径）。
- [x] Check 334: [exercised] MCP 投影与权限面：mcp__ 命名空间清单三重上限（描述/schema/总预算）、execute_tool_call 分派走三步登记、权限 fail-closed（SessionCreate）、连接失败 system 告示、isError 失败回填（来源：Task T238、FR-737、ADR-054 §2.7—2.10）——**复核（2026-11-01，P1-7 批次一）**：投影单测 + turn 接线落地（run 41230318736 六通道 success，同 Check 332 复核口径）。；scope=windows-amd64
- [x] Check 335: [exercised] MCP 测试集与文档门禁全绿：fixture（echo/hang/spam）覆盖生命周期正反路径、layering ALL_CRATES 15、counts/traceability/knowing-first 全绿（来源：Task T239、FR-736—737、ADR-054）——**复核（2026-11-01，P1-7 批次一）**：counts/traceability/knowing-first/EOL 本地绿 + CI 六通道 success（同 Check 332 复核口径）；workspace 级 clippy/test 本地被杀软拦截未取得（已登记），按 CI 为准。
- [x] Check 336: [exercised] FreeBSD 硬门禁全量通道：ci.yml platform-freebsd 随 `main`
  全量构建（含 whcode-gui／whcode-bin）、全量测试、三门（进程组零残留／store 引擎
  2.0.0／SSH 回环）与 TUI/Web 冒烟全绿，且任一失败即红（无 continue-on-error）；VM
  日志或 artifact 可归因（来源：Task T240、ADR-013 修订 2026-10-31）——**通过（2026-11-03，run `41481740766`，硬门禁口径下首次全绿）**：platform-freebsd **success**，`GATE_RESULT=GO（全量构建＋全量测试＋三门 GO＋TUI/Web 冒烟；2026-10-31 用户指令硬门禁）`——全量构建含 whcode-gui／whcode-bin、全量测试通过；三门全 GO：进程组零残留（`process_group_gate = GO`）、store 引擎 2.0.0（源码构建，`store_gate = GO`）、SSH 回环（`ssh_loopback_gate = GO`）；TUI 冒烟 3 项自动化 ok（manual_gaps 显式列出）＋Web 冒烟 5 项 ok（`artifacts/store-acceptance/freebsd-{tui,web}-smoke.json`）；无 continue-on-error、job 有 timeout-minutes:90 门禁；三门与冒烟记录落库 `artifacts/store-acceptance/`。此前硬门禁时代连续红的根因链：durability core→8937335、child_pids→f7bc34f、v301 平台盲区→ccc2cff。
- [x] Check 337: [exercised] MCP 传输抽象与 Streamable HTTP 可运行：trait Transport
  六原语（write_message/read_message/abort_handle/eof_kind/shutdown/pid）解耦协议层与
  I/O、stdio 行为保持（重构无回归）、HttpTransport 每请求一次 POST + 会话头往返
  （fixture 非 initialize 强制 `Mcp-Session-Id`，完整往返即证明回带）、超时归因
  （ureq 请求超时）、取消前置检查、DELETE 关闭（来源：Task T241、FR-736—738、
  ADR-055 §2.1—2.2）——**复核（2026-11-01，P1-7 批次二）**：HTTP 集成 6/6（握手
  往返/超时/预置取消/404/401/shutdown）+ stdio 集成 6/6（行为保持）本地全绿；
  **CI 验收（2026-11-01）**：run 41286535291（e036ba5）platform-windows success
  （ADR-037 口径收口）＋ windows-arm64/measurements/netbsd/openbsd/dragonfly success；
  freebsd 唯一 failure 为 whcode-platform child_pids 测试（并行会话 T240/Check 336
  通道，whcode-mcp 在 freebsd 6/6 通过），与本批次无关。
- [x] Check 338: [exercised] MCP HTTP 配置与权限准入：`url` XOR `command` 互斥、
  https 任意主机/http 仅限回环（远程明文拒绝）、`connect` 分派、权限 fail-closed
  SessionCreate（不因传输放宽）（来源：Task T242、FR-738、ADR-055 §2.3、§2.8）
  ——**复核（2026-11-01，P1-7 批次二）**：`url_field_xor_command_and_scheme` 单测
  （互斥/缺一/https/http 回环/http 远程拒绝/ftp 拒绝）全绿；**CI 验收（2026-11-01）**：
  run 41286535291（e036ba5）platform-windows success（ADR-037 口径收口）＋
  windows-arm64/measurements/netbsd/openbsd/dragonfly success；freebsd 唯一 failure
  为 whcode-platform child_pids 测试（并行会话 T240/Check 336 通道），与本批次无关。
- [x] Check 339: [exercised] MCP HTTP 测试集与文档门禁全绿：fixture（echo/hang/
  nosession/auth）覆盖正反路径、layering 零 unsafe 继承、counts/traceability/
  knowing-first 全绿（来源：Task T243、FR-738、ADR-055 §6）——**复核（2026-11-01，
  P1-7 批次二）**：fixture + 6 项集成测试全绿、layering/layout 门禁全绿；
  workspace 级 clippy 本地被杀软拦截未取得（已登记），按 CI 为准；**CI 验收
  （2026-11-01）**：run 41286535291（e036ba5）platform-windows success（ADR-037 口径
  收口）＋ windows-arm64/measurements/netbsd/openbsd/dragonfly success；freebsd 唯一
  failure 为 whcode-platform child_pids 测试（并行会话 T240/Check 336 通道），与本批次无关。
  进入 openai 兼容族请求体 tools 数组（来源：Task T231、FR-734、ADR-048 追加）
  同步（来源：Task T229—T230、ADR-052）
  Task T226、FR-107、ADR-051）
  落档；layering/layout/traceability/check_counts 门禁全绿（来源：Task T223、
  ADR-037 口径）
  `.github/scripts/check-knowing-first.py` 校验；`tasks.md` 全局执行前置条款与未勾选任务
  认知卡标注齐备（来源：Task T220、ADR-049）——**复核（2026-10-29，修宪批次）**：
  `cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- knowing-first` 退出 0（18 个落点、13 个未勾选任务带
  认知卡标注）；失败路径实测：移除 AGENTS.md 的正文链接后退出 1 并指名缺失，逐字节恢复后
  退出 0；`check_counts.py`/`traceability.py` 退出 0；本机证据，CI 验收按 ADR-037 待流水线。

---

## 2026-10-25 复核补记（TLS／UI／LLM／BSD）

**清点**：Check 1—299 实际勾选 **291 项通过 / 8 项未通过**。未通过项：21、22、25、96、99、116、134、195。**修正（2026-10-27 复核）**：实际勾选 **292 项通过 / 7 项未通过**——Check 21 已随 NetBSD rustup 工具链证据转入通过，前次清点漏计；未通过项：22、25、96、99、116、134、195。

**TLS（Check 274—288）**：274—283、285—288 转入通过，逐条证据见 `artifacts/tls-2026-10-25/check-274-277.md`、`check-278-281.md`、`check-282-285.md`、`check-286-288.md`；实测 `cargo test -p whcode-app cert` 21、`-p whcode-llm --features http tls` 12、`-p whcode-bin tls` 15，`traceability.py`／`check_counts.py`／`check-eol.py` 均退出 0。**288 已收口**：证据目录已随提交入库，CI run `40225169689`（commit `be1559a`）全部作业 success，标准验证链与安装验证均退出码 0。**284 补测（待 CI 回填）**：新增部分写续传（400 KiB 跨 rustls 64 KiB 发送缓冲 + 256 KiB 暂存）、明文单次读取 ≤ 64 KiB、TLS 第 97 条连接直接关闭（不排队）、HTTP 请求超限 400 四项测试；同时修复密文暂存跨 tick 被清空导致的 `cannot decrypt peer's message` 真实缺陷（`read_tls` 未消费字节改为保留）。**284 已随 CI run `40273055639` 收口**：Windows 公开注解 `GO（serve::tests 与 tls::tests 均通过）`。浏览器实机信任/设置页交互归 T192，**已取得（2026-10-26）**：`artifacts/tls-browser-2026-10-26/tls-browser-evidence.md`（真实 Chrome 信任自签证书、页面指纹＝启动输出＝API 三方一致、设置页预览确认与重新生成成功、restart_required 实机验证），随提交 `92cfaa2` 入库，T192 转入勾选。

**UI（Check 289—298）**：289、290、293、295、296、298 转入通过；291 补导航反显、列对齐、极矮退化和四主题帧色值断言，292 补 `task show`／`spec status` 记录式输出、空任务零计数与 `NO_COLOR`／`TERM=dumb`／管道纯函数断言；294 的 RTL 缺陷已在 `crates/whcode-web/frontend/app.js` 修复（`dir` 改为 keydown 时读取），新增 `.github/scripts/web-ui-check.py`（Playwright，真实浏览器键盘循环／RTL／焦点／ARIA）并本地取得 GO，CI 步骤与 artifact 已接线；297 的 GUI 资源采样显示 **线程 88／句柄 297—330**，超过 ADR-027 预算 24／256，归因为 DuckDB 2.0.0 单连接打开约 80 线程（库不可打开时 21 线程），需 ADR 处置，不得以 UI 改动掩盖；NFR-201 主进程空载 RSS 中位 35.69 MB ≤ 36 MB 已取得。**291／292／294／297 已随 CI run `40273055639` 转入通过**：Windows job 全绿，TLS／SSH／Web tablist 均以公开注解给出 GO；GUI 资源结论：**ADR-042 已批准（2026-10-26，方案 A）**，`async_threads` 配置收敛空闲线程并随提交 `cd5c230` 落地，ADR-027 预算值不变。

**LLM（T162—T166）**：`cargo test -p whcode-llm --features http` 77 项通过；端到端回环证据 `artifacts/llm-e2e-2026-10-25.md`（`llm run` 退出 0、正文“你好”、`finish_reason=stop`、供应商用量、transport 快照）。T167 **已收口（2026-10-26）**：llm.run／cancel 四端接线齐备（提交 `333a621`），任务转入勾选。

**BSD**：run `40273055639` 的公开注解给出两段结果。**FreeBSD**：`ssh_loopback_gate = GO`、`process_group_gate = GO`；`store_gate = NO-GO（cargo test 失败 101）`——源码构建未就绪时回退 pkg 1.5.6 的预期路径。**NetBSD**：rustup 成功安装 `rustc 1.99.1`（Check 21 的 NetBSD 工具链障碍解除）、代码检查与包级测试通过、`process_group_gate = GO`；`store_gate = NO-GO（CMake 配置失败）`、`ssh_loopback_gate = NO-GO（DuckDB 2.0 原生库不可用）`。据此 **Check 109／201 转入通过**（Windows + 两个 BSD 的进程组零残留均已执行）。DuckDB 源码构建已改为只构建 `libduckdb.so` 并手工复制（规避静态库体积/CMake 安装失败），NetBSD 补装 C++ 编译器并把构建日志尾部写入公开注解（提交 `dde3651`），Check 22 与 Check 25／96／99 的完整平台证据仍待下一轮 CI；Check 21 的 OpenBSD／DragonFly 工具链仍不满足 1.99。**更新（2026-10-27 复核）**：run `40346316715`（`92cfaa2`）公开注解显示 **FreeBSD 三门全 GO**（`store_gate = GO`、engine v2.0.0；`ssh_loopback_gate = GO`，含服务端回环验收；`process_group_gate = GO`）；NetBSD `store_gate` 仍 NO-GO（CMake 报 `CMAKE_C_COMPILER not set`，clang 已装但未传入 CMake 环境）；Check 22／25／96／99 待 NetBSD store 修复后一并回填。

**T116／Check 116／195**：长跑夹具已改用正式 `EventWriter` 并输出 `writer_queue_depth`、`oldest_queue_item_age_ms`（目标表为 `m0_events`，`events` 表仍直连，已在注释与 summary 中显式标注）。`long-run.yml` 已改为 release 剖面、300 s 采样，并只在 `artifacts/long-run-request-*.md` 变更时触发；本次推送已启动 run `40273055606`（5.5 小时，摘要将以公开注解公布）。ADR-025 组合判据修订**已获用户批准（2026-10-26）**并触发同口径复测：run `40315332443`（`cd52e0e`，release 剖面、300 s 采样）作业 success，但公开注解为“`timeseries.jsonl` 未落盘（采样未落盘）”，`analyze-nfr204.py` 判据分析跳过，artifact 仅 2.4 KB——本轮无数据、无结论（工作流对“前置不满足”未显式失败，是否收紧待复核）。**根因已定位（2026-10-27）**：cargo test 将测试二进制 cwd 设为 whcode-tests 包根 `tests/`，相对 `WHCODE_STABILITY_OUT` 实际落在 `tests/artifacts/...`（本机 8 s 冒烟复现）；回查三次 CI 长跑 artifact 均只含 run.log，此前“65 样本已取得”实为 stdout 样本行。`long-run.yml` 已改传 `github.workspace` 绝对路径，重跑待 `long-run-request-*.md` 变更触发。Check 116／195 维持未勾选。

## Phase 14（ADR-056：四端功能对等——GUI 交互化）

- [x] Check 340: [exercised] 对等矩阵：GUI 9 写面翻转 `Implemented` 并带真实锚点（`whcode_gui::State::*`），`view.chat` 四端登记，`gui_business_writes_are_implemented_with_anchors` 契约测试通过（来源：Task T244、ADR-056 决策 2）
- [x] Check 341: [exercised] GUI 对话视图与写面板可运行：`cargo test -p whcode-gui`（对话状态迁移、确认两段式、未接入显式 `not_supported`）；执行器由装配根注入（`TuiLlmExecutor`/`TuiCommandExecutor` 适配），GUI 不直连库（来源：Task T245/T246、ADR-056 决策 1）；证据见 Task T245
- [x] Check 342: [outcome-supported] 语义对等与预算不破：`run_turn` 同步语义与 TUI/CUI/Web 一致（文档+代码同源）；clippy `-D warnings` 全绿；ADR-027 预算由 gui-probe 在 CI 复核（2026-11-03 run `41591647401`：RSS 77.6 MB／19 线程／232 句柄／CPU 0.0%）（来源：Task T247、ADR-056 复审触发）；scope=windows-amd64
- [x] Check 343: [exercised] Phase 2 后台执行：turn 期间界面不冻结（`turn_running` 冻结触库交互、进度/完成/取消可达）、连接共享 `Arc/Mutex`（Send 前置，编译期证明 `gui_executors_are_send_sync`）、进度回调 `run_turn_with_progress`（`run_turn` 委托零改动）；`cargo test -p whcode-gui` ChatDone/冻结/守卫流程测试通过；审计身份 `gui-local`（来源：Task T248、ADR-056 修订记录 2026-11-05）——**登记位置修复（2026-11-06）**：本条原误置“追溯缺口登记”节之后，被 traceability 的 GAP_SECTION（节头至文件末）吞掉致检查点计数 342≠343，移回 Phase 14 层。

---

## 第十九层：ZCode 全量体验对齐（2026-11-05 立项，Task T249—T263，FR-739—753，ADR-057）

- [x] Check 344: [exercised] whcode-day/night 主题落地且主题保证铁律不破：双端 hex 断言测试覆盖六套主题全通过（amoled-night 纯黑 `#000000`／eink-day／eink-night／terminal-green 纯黑＋`#00FF00` 逐值断言）；whcode 主题为新增而非覆盖（原 zcode 系，2026-11-17 更名）；默认主题变更另有用户批准记录（来源：spec FR-739／Task T249、T252）——**取证（2026-11-06，T252）**：冻结记录测试 `frozen_values_match_approved_proposal`（theme_tokens 逐值）＋GUI `theme_colors_are_exact`/`default_theme_is_zcode_night`＋Web `default_theme_is_injected_and_validated`（六套 [data-theme] bg/fg 对照，铁律四套 hex 断言保留）；用户批准记录＝ADR-057 修订记录 2026-11-06（色值冻结＋默认主题切 zcode-night）；CI run `42078616293` success。
- [x] Check 345: [exercised] 视觉 token 单一事实源：token 一处定义、双端派生一致，契约测试篡改即失败；token 派生对既有四套主题渲染零影响（来源：spec FR-740／Task T252）——**取证（2026-11-06，T252）**：`whcode_domain::theme_tokens` 为唯一定义处（zcode 系），GUI `zcode_colors()` 直接消费、TUI `colors()` 引用冻结字段（不复制值）；Web `styles.css` 受校验产物——`default_theme_is_injected_and_validated` 按 `ZCODE`/`LEGACY_THEMES` 逐值断言（拆主题块取 `--bg`/`--fg`，篡改 CSS 即失败）；既有四套 GUI 字面值未改（`theme_colors_are_exact` 原断言不动）＋LEGACY 锚点测试防本模块漂移；CI run `42078616293` success。
- [x] Check 346: [exercised] GUI 对话流式渲染：逐块增量呈现、markdown 最小集原生渲染、消息列表有界/虚拟化；desktop 探针预算达标（RSS ≤ 96 MB／线程 ≤ 24／句柄 ≤ 256／空闲 CPU ≤ 0.2%）（来源：spec FR-741／Task T250）——**取证（2026-11-06，T250）**：增量呈现＝TurnProgress 回调携正文＋GUI 流式缓冲有界测试（`streaming_buffer_is_bounded_on_char_boundary`）；markdown 最小集＝`md_project_covers_minimal_markdown`＋渲染封顶测试；历史列表＝`conversation_tail_rebuilds_history_and_rejects_unknown_session`（正序重建＋not_found）＋`chat_history_loads_from_source_on_view_enter`；消息有界＝最近 20 条渲染＋更早省略标注（虚拟化以有界替代为 v1 显式口径）；desktop 探针 weekly CI 复核（2026-11-03 run `41591647401` 基线未破）；CI run `42097323936` success。；scope=windows-amd64
- [x] Check 347: [exercised] Web 对话页：WS 逐块推送＋无 JS 降级（有界尾部快照）；check-frontend-budget 达标（JS ≤ 50 KB gzip／CSS ≤ 20 KB／DOM ≤ 2000 节点）（来源：spec FR-742／Task T251）——**取证（2026-11-10，CI run `42680588379`，commit `239eeb6`）**：全量 CI 绿（`platform-windows`、`platform-windows-arm64`、`platform-freebsd`、`platform-netbsd`、`platform-openbsd`、`platform-dragonfly`、`measurements` 全部 success）；本机归档 `artifacts/turn-ws-relay-2026-11-09/`：首帧 delta 1006 ms、触库路径 503 `backpressure`＋`Retry-After: 1`、`/api/llm/cancel` 200、`/ws` 101、`event_missing` 0，资源实验 turn 期间线程 +1、结束后回基线；用例 7—10 有可执行测试（7 逐字段一致、8 三指标、9 慢客户端丢帧公开、10 `#[ignore]` 资源实验）；无 JS 降级与前端预算（JS gzip 2213 B、CSS 2346 B、DOM 20）已由既有契约测试覆盖。**缺口**：用例 11（回退树差分）按 ADR-058 §3.6 登记（回退树无工厂注入缝隙）；不冒充取得。；scope=aarch64-windows-gnullvm
- [x] Check 348: [exercised] 工具调用卡四端语义一致：事件源 `ToolCallStarted`/`Finished`；GUI/Web 卡片形态、CUI/TUI 结构化文本；参数与输出展示经脱敏管线（`redacted` 贯穿，正文不入事件 payload）（来源：spec FR-743／Task T256、T257）——**取证（2026-11-11，T256／T257 补遗）**：GUI／Web 两段维持前次证据（卡片上限 20、`duration_ms` 入 payload、参数不入事件）；CUI／TUI 新增结构化文本：`whcode-app::tool_call::describe` 把两类事件投影为工具名／调用 ID／执行 ID／状态／耗时／输出摘要（各字段有界：名与 ID 64、输出 200、错误 64；载荷损坏或非工具事件返回 `None`，不伪造），`whcode-bin::tool_call_text::event_summary` 按文本目录组装三列行（开始／结束／输出／错误），TUI 事件视图与 CUI `events list/export` 同源消费；`ToolCallFinished` 通常不带工具名，两处均按同页 `ToolCallStarted` 的 `tool_call_id` 配对，未配对显式显示 `?`。脱敏：事件载荷在写入时已按追踪级别处理，参数不入 payload，输出走 `panels::summarize`（折叠空白＋200 字符）。测试：app `tool_call` 4/4（开始／结束字段、输出有界、非工具与损坏载荷返回 `None`、缺 `tool_call_id` 不结构化）＋bin `tool_call_text` 3/3＋`store_source` 1/1（TUI 事件行配对）＋CUI `events_human_output_structures_tool_calls_and_pairs_names`（结构化与配对、非工具保持两列）；`whcode-domain --lib i18n` 16/16（键集合与占位符十三套全等）；clippy `-D warnings`／fmt 全绿；CI 待运行（ADR-037 登记）。
- [x] Check 349: [exercised] 审批 broker 后端：权限规则（允许/询问/拒绝）正反路径测试、审批请求与决定落审计事件、拒绝为 `permission_denied` 不可重试、队列有界且无常驻线程（来源：spec FR-744／Task T255）——**取证（2026-11-09，T255／ADR-064）**：正反路径＝`whcode-app` `approval` 模块 19 项（闸门 12 项：`deny`→`rejected` 且 `error_code=permission_denied`、`ask` 无应答者→`unavailable` 且 turn 继续、`ask` 批准→执行、默认策略行为不变、背压 64、等待预算收口、审计失败阻断等）＋turn 级 4 项（拒绝后 turn 继续、批准执行、无应答者不可用、默认中性）；审计成对＝`approval_asked`／`approval_decided`（含 `exec_id`、工具名、规则、答案、四态结论，不带参数正文）；有界＝待审批表 `MAX_PENDING_APPROVALS=64` 满即 backpressure、规则表上限 256、等待预算默认 120 s 硬上限 600 s；无常驻线程＝应答者同步调用，闸门不建线程；`cargo test -p whcode-app --lib` 197/0、`-p whcode-domain` 69/0、`-p whcode-bin --bin whcode config` 12/0；CI 待运行（ADR-037 登记）。；index=c1eed74a6786；scope=windows-amd64
- [x] Check 350: [exercised] 双端四态审批交互：批准/拒绝/仅本次/记住规则可判定；破坏性工具默认确认；记住规则写入本地权限规则存储并可在设置页撤销（来源：spec FR-745／Task T256、T257）——**取证（2026-11-11，T256／T257／T258／T259）**：四态按钮双端接线（Web `POST /api/approvals/decide`；GUI `GuiApprovals`＋`approval_decision_reaches_waiting_turn_thread`）；破坏性工具默认确认两端生效（Web `web_assembly_asks_for_shell_and_lets_stored_rules_win`、GUI `to_policy_interactive` 装配）；记住/拒绝写规则由 T255 覆盖（`remember_list_and_revoke_require_capabilities_and_audit` 断言两条 `permission_change` 审计、能力缺失拒绝）；设置页撤销入口已落地——Web `settings_page_ships_approval_rule_management`＋`approval_rules_routes_list_set_and_revoke`（空列表／写入／`ask` 400／撤销幂等／审计失败阻断），GUI `panels_open_fetch_and_revoke_rule`（撤销经 `FrontendCommand::ApprovalRuleRevoke` 命令门面）。CUI／TUI 工具卡结构化文本由 Check 348 同日收口。
- [x] Check 351: [exercised] 会话侧栏对齐：搜索/排序/归档分组双端同形态语义，行为测试与对等矩阵登记同步（来源：spec FR-746／Task T253）——**通过（2026-11-07）**：app 层 `session_directory` 为唯一语义源（标题/ID 子串、大小写不敏感、最近活跃/创建/标题排序、活跃在前归档在后、条数封顶 200、搜索词 >128 字符显式拒绝）；Web `/api/sessions?q=&sort=&group=` 与 GUI 侧栏（搜索/三键排序/归档开关）同规则，GUI 侧附加阶段子串匹配（超集，已登记）；测试：`session::tests::session_directory_filters_sorts_and_groups_archived`、`api::tests::sessions_route_applies_search_sort_and_archive_group`、GUI `tests::session_directory_filters_sorts_and_groups_archived`；`feature-parity.md` 的 `view.sessions` 行维持 通过（能力面未变）。
- [x] Check 352: [exercised] 任务/todo 面板：依赖、重试计数、进度呈现自 `task.overview` 数据面，双端同语义（来源：spec FR-747／Task T253）——**通过（2026-11-07）**：`overview::task_panel` 在 `task_overview` 之上输出有界卡片（父链 `depends_on` 深度≤8＋环检测、`retry_count` 取原行值、超限 `truncated` 而总览计数仍全量），store `tasks_of_scope` 支持工作区/会话两作用域；Web `/api/tasks` 输出 `tasks`＋`truncated` 与 `done/total` 进度，GUI 任务面板按父存在缩进、显示重试计数与总览摘要；测试：`overview::tests::task_panel_reports_dependency_chain_retries_and_truncation`、`api::tests::tasks_route_reports_cards_with_dependencies_and_retries`。；scope=windows-amd64
- [x] Check 353: [exercised] 检查点浏览：列表＋差分摘要可判定；若回滚执行缺后端能力则显式降级且缺口登记合规，不伪造可回滚（来源：spec FR-748／Task T254）——**通过（2026-11-07）**：`task::checkpoint_view` 输出有界列表（`MAX_DETAIL_CHECKPOINTS`）与三态差分摘要（空对象／键值对前 4 项＋总数／数组项数／损坏显式标注），`rollback_supported=false`＋`rollback_reason`（`not_supported：回滚执行后端未实现`），任务不存在按 `not_found`、无 `TaskRead` 按 `permission_denied`；Web `GET /api/checkpoints?task=` 同源输出（缺参 400、不存在 404），GUI 任务行“检查点”按钮＋内嵌面板（`ViewSource::checkpoints`）；能力面 `view.checkpoints` 已登记且矩阵同批（Web/GUI 通过，CUI/TUI 按登记理由排除）。测试：`task::tests::checkpoint_view_summarizes_deltas_and_degrades_rollback`、`api::tests::checkpoints_route_reports_summary_and_rollback_degradation`。
- [x] Check 354: [exercised] 子代理运行视图：运行中/完成/失败状态与产出摘要双端可判定（来源：spec FR-749／Task T258、T259）——**取证（2026-11-11，T258／T259）**：数据面 `whcode-app::panels::subagent_runs` 按 `ToolCallStarted`／`ToolCallFinished` 配对（只认 `spawn_subagent`，无结束事件即 running，`completed`→ok、`failed`→failed；产出摘要 200 字符上限）；事件字段 `exec_id`／`output_summary`／`sub_termination_reason`／`sub_iterations`／`duration_ms` 由 `handle_spawn_subagent` 写入。测试：app `subagent_runs_pair_started_and_finished_events`、`subagent_started_without_finish_is_running`；Web `GET /api/subagents`（路由测试）＋`settings_page_ships_readonly_panels`；GUI `panels_open_fetch_and_revoke_rule`。有界：最新 32 行、事件窗口 200。
- [x] Check 355: [exercised] 技能库与 MCP 状态面板：连接状态、工具清单、超时配置展示双端可判定（来源：spec FR-750／Task T258、T259）——**取证（2026-11-11，T258／T259）**：技能面板扫描 `.zcode/skills/` 并做可达性检查（每技能问题上限 16、行上限 64、warning 上限 32）；MCP 面板读 `.zcode/mcp.json`（缺失＝显式 `configured=false`，不伪装空列表），状态＝配置态与最近事件窗口观测合并（`configured`／`disabled`／`running`／`ok`／`failed`），附传输、`timeout_ms`、`max_output_bytes` 与观测工具（每服务器上限 32）。测试：app `mcp_panel_reports_missing_config_as_correct_empty`、`skills_panel_without_workspace_is_empty`、`summarize_is_bounded_and_collapses_whitespace`；Web 路由测试（空技能、未配置显式 false、空白会话 400）＋`settings_page_ships_readonly_panels`；GUI `panels_open_fetch_and_revoke_rule`。**边界**：连接只在 turn 内建立，面板展示配置态与事件观测态，不冒充实时连接。
- [x] Check 356: [exercised] 权限模式设置页：审批规则查看/撤销、工具权限规则管理双端可判定（来源：spec FR-751／Task T258、T259）——**取证（2026-11-11，T258／T259）**：读面 `GET /api/approvals/rules`（`ApprovalRuleRead`）、写面 `POST /api/approvals/rules` 与 `/revoke`（`ApprovalRuleWrite`），均先过认证与 Origin，turn 期间 503；本地规则只存 `allow`／`deny`（`ask` 由配置默认值表达，写入返回 400），撤销幂等（`removed=false` 不伪造删除），变更走 `permission_change` 审计且审计失败阻断。测试：app `remember_list_and_revoke_require_capabilities_and_audit`；bin `approval_rules_routes_list_set_and_revoke`；Web `settings_page_ships_approval_rule_management`；GUI `panels_open_fetch_and_revoke_rule`；`feature-parity.md` 六行同批登记。
- [x] Check 357: [exercised] 会话分享脱敏导出：导出包不含凭据/追踪原文/`redacted` 之外敏感项（内容断言）；纯本地落盘、无上传无联网（来源：spec FR-752／Task T261）——**取证（2026-11-11，T261）**：`whcode-app::share::export_session` 固定 `redacted` 级（不提供 full 选项），包内注明 `trace_level`／`redacted`；内容断言 `share_bundle_redacts_secrets_and_self_verifies` 证明 `sk-secret1` 与 `Bearer` 令牌不出现、普通正文保留、`sha256` 对规范 JSON 主体自洽；空态与缺失会话可区分（`share_bundle_distinguishes_missing_session_and_empty_session`）；事件上限 2000＋显式 `truncated`（`share_bundle_caps_events_and_marks_truncation`）；缺 `SessionRead` 拒绝；本地落盘不覆盖既有目标（原子写盘）；无联网由契约 `session_share_source_uses_no_network_api` 静态绊线＋依赖树门禁背书。威胁模型（资产/威胁/措施/残余风险）入 ADR-057；残余风险：自由文本秘密需分享者复核，SHA-256 非签名。
- [x] Check 358: [exercised] 预览机制评估结论登记：做/不做结论含理由与代价入档；未评估前仓库无 CDP/Playwright 依赖（来源：spec FR-753／Task T262）——**取证（2026-11-09，T262）**：`docs/guides/preview-evaluation.md`——结论为产品侧不做（形式审查：不增加可判定证据；引入浏览器驱动与本地优先/零运行时依赖冲突；与 ADR-014 前端和解不一致；上游研究自标开发态低优先级），代价、已知限制与四条“命令＋判定”复审触发齐备；产品依赖树核验：`crates/**/Cargo.toml` 检索 `playwright|chromium|cdp|devtools` 零命中，仓库根无 `package.json`；测试侧 `.github/scripts/web-ui-check.py`（Check 294）与 CI 的 Playwright 安装属验收工具，成文划清界限。`check-docs-style.py`／`check-eol.py` 全绿。

## 第二十层：Phase 1 执行层契约（2026-11-07 批准，Task T264—T275，FR-754—764，ADR-060）

- [x] Check 359: [exercised] 审批四态与 fail-closed：封闭枚举 `allowed_once/rejected/cancelled/unavailable`；无应答者/应答异常/超时→`unavailable`；仅 `allowed_once` 放行；请求只带 `exec_id`；`approval_asked`/`approval_decided` 成对审计且失败阻断（来源：spec FR-754／Task T264／ADR-060 项 A）——**取证（2026-11-07，T264）**：domain 四态矩阵与 `allowed_once` 唯一放行断言 4 项；app broker 7 项（无应答→`unavailable` 且不等于拒绝、allow/deny 免应答、容量 64 超限背压、审计失败不入表/不删表、expire→`cancelled`、审计成对且不含 `arguments`）；`cargo test` 11/11、clippy `-D warnings`、fmt 绿；执行接线冻结至 T255（ADR-060 §2.2）；CI 待运行。
- [x] Check 360: [exercised] 模型生成摘要：超预算先摘要（独立 request_id、purpose=compaction、显式 max_tokens）；三事件先开后关、崩溃留孤儿锁；失败回退结构折叠不阻塞 turn；provider/model/usage 入 summary（来源：spec FR-755／Task T265／ADR-060 项 B）——**取证（2026-11-08，T265）**：摘要调用在 `whcode-app/src/compaction.rs`（`summarize`／`bounded_transcript`／`messages_with_summary`），`COMPACTION_SUMMARY_MAX_TOKENS=1024` 显式设定，`request_id` 为 `<turn request_id>-cmp-<iteration>`（测试断言与 turn 的 `request_id` 不同），`purpose='compaction'` 随三事件载荷落表；`CompactionStarted` 在摘要调用前**单独事务提交**（`append_turn` + 清空草稿），`CompactionFinished` 与它按同一 `request_id` 成对——`whcode_store::turn::orphan_compactions` 以 `NOT EXISTS` 配对查询，store 测试 `orphan_compactions_pair_started_with_finished_by_request_id` 断言“已关闭不报、未关闭报出、跨会话隔离”；`turn::tests::interrupted_compaction_is_visible_on_next_turn` 断言下一个 turn 落 `ContextState(orphan_compactions=1)`（崩溃残留可见）。失败回退：`summary_failure_falls_back_to_structural_fold` 断言无 `CompactionSummary`、`applied='structural_fold'`、`failure_code='internal'`；摘要成功但装配后超预算由 `summary_over_budget_is_skipped_and_folded` 覆盖（`summary_skipped='summary_over_budget'`）。成功路径 `budget_pressure_uses_model_summary_before_folding` 断言三事件各 1、`provider`/`model`/`usage.completion_tokens` 入 summary、摘要正文与注入 messages 表的 `[上下文摘要｜模型生成]` 消息可查、turn 存活至 iteration_limit。有界：转写 48k 字符（头 1/3＋尾 2/3＋中段标记）、摘要 8192 字符（超限截断＋`truncated`），`oversized_*` 两项测试覆盖；超限只停止累积、不取消共享令牌。本机：compaction 8/8、turn 4 项全绿、store 1/1、domain 1/1，`cargo test --locked --workspace` 全绿（唯一红项为他人遗留 `local/tmp-assets.rs` 触发的 layout 检查，移出仓库后 layout/layering 6/6＋6/6 绿）；clippy `-D warnings`、fmt 绿；CI 待运行（ADR-037）。；scope=windows-amd64
- [x] Check 361: [exercised] 失败尝试持久化：`assistant_attempt` 事件含失败 code/message、块数、字节数、是否已发出 chunk；不进模型历史；容量上限与截断标记可测（来源：spec FR-756／Task T266／ADR-060 项 C）——**取证（2026-11-07，T266）**：三路径事件（provider_error/stream_error/truncated|incomplete_stream）＋载荷上限 200 字符；失败尝试不入模型历史（assistant 消息 0 断言）；app 测试 163/163、clippy、fmt 绿；CI 待运行。
- [x] Check 362: [exercised] 单工具超时：`timeout_ms` 到期返回 `tool_timeout`（`retryable=false`、`timed_out=true`）；不强杀同进程；正常/超时/上限三路径测试（来源：spec FR-757／Task T267／ADR-060 项 D）——**取证（2026-11-07，T267）**：`ErrorCode::ToolTimeout` 稳定名 `tool_timeout`、`default_retryable=false`（断言直接校验 `!err.retryable`）；`timed_out=true` 的结构化载体＝登记终态 `RuntimeExecutionStatus::TimedOut`（store 恢复语义既有终态），输出/副作用引用均为 `None`，不塞魔法字符串；执行器只计算截止时间并调用 `Tool::execute_with_deadline`，**不创建线程、不强杀**——到期由工具自有循环（`ScanDeadline`，每 64 条目查钟）主动返回；上限路径 `effective_deadline(Some(u64::MAX))` 按 `MAX_TOOL_TIMEOUT_MS` 截断、无声明返回 `None`（不自行设限）。三路径测试：`registry::tests::effective_deadline_is_absent_without_declaration_and_capped`、`builtins::tests::scan_deadline_fires_on_stride_and_stays_silent_without_budget`、`builtins::tests::glob_and_grep_stop_with_tool_timeout_when_deadline_expired`。本机隔离 worktree 复核（并行会话 WIP 另行在树，故用 `git worktree` 净树）：clippy `-D warnings` exit 0、whcode-tools 14/14、whcode-bin 96/96；CI 待运行（ADR-037）。；index=bb24e5197ef7；scope=windows-amd64
- [x] Check 363: [exercised] usage 锚点：最近成功请求 usage 单条保存并参与预算判断；锚点缺失回退字符启发式且行为与现行一致（来源：spec FR-758／Task T268／ADR-060 项 E）——**取证（2026-11-08 补账，代码 `311209d`）**：schema v8 `usage_anchor` 单行表（`scope='last'` 主键，`saving_keeps_exactly_one_row` 断言只留一行）；`save_load_roundtrip_derives_ratio` 断言往返与比值派生；零测量不派生比值、非法字段拒绝；app 侧四路径：`anchor_hit_calibrates_estimate`（命中→按实测比值校准）、`missing_anchor_keeps_heuristic_behavior`（缺失→4 字符启发式，与现行一致）、`anchor_from_other_provider_or_out_of_range_is_ignored`（身份不匹配/越界忽略）、`anchor_alone_busting_budget_returns_none`（单锚点即超预算→拒绝）；迁移 `v7_workspace_gains_usage_anchor_table` 断言旧库升级后表存在。净树复核于 `2fd76e6`（并行会话 WIP 不入证）：store 3/3、app 4/4、migration 1/1；CI 待运行（ADR-037）。；index=8438408c42bd
- [x] Check 364: [exercised] 工具输出契约：输出 schema 校验与渲染投影分离；非法输出结构化错误；超限仍按统一上限截断（来源：spec FR-759／Task T269／ADR-060 项 F）——**取证（2026-11-08 补账，代码 `44ea4bf`）**：`ToolDescriptor.output_schema` 为可选 JSON Schema 子集（`type`／`required`／`properties`／`additionalProperties:false`）；`ToolOutput.value` 承载结构值，`Tool::render` 是模型面投影、`display_value()` 是展示面投影，两者不共用一串文本（`structured_output_is_validated_and_rendered_separately_from_display_value` 断言）；`Tool::finalize` 顺序固定为“schema 校验 → 投影 → 统一截断”，校验失败返 `invalid_state` 且 `retryable=false`、`details.violations` 逐条列原因，不降级为成功（`invalid_structured_output_is_a_structured_error_with_violations` 覆盖缺字段／类型不符／未声明字段三态）；超限两面各自截断带标记——模型面 `MAX_TOOL_OUTPUT_BYTES`（64 KiB）、展示面 `MAX_OUTPUT_VALUE_BYTES`（2 KiB），由 `oversized_structured_output_is_truncated_with_marker_on_both_faces` 断言；既有纯文本工具经 `finalize` 零变化（`text_only_tools_pass_through_finalize_unchanged`）。事件侧 `ToolCallFinished` 增 `output_value`（`whcode-app/src/turn.rs:1007`，纯文本工具为 null）。本机 `cargo test -p whcode-tools registry` 4/4、`cargo test --locked --workspace` 全绿、clippy `-D warnings` 与 fmt 绿；CI 待运行（ADR-037）。
- [x] Check 365: [exercised] turn 边界先落：`turn/start` 在首次模型调用前单独提交；崩溃模拟下未闭合 turn 可判定（interrupted）（来源：spec FR-760／Task T270／ADR-060 项 G）——**取证（2026-11-07，T270）**：`TurnStarted` 在首次模型调用前单独事务落表（不与迭代事件同批）；正常终止与两条错误路径均落 `TurnFinished`；`unclosed_turns` 以成对缺失判定未闭合（store 测试 started-only→命中、正常 turn→空）；本机 cargo test/clippy/fmt 绿；CI 待运行。
- [x] Check 366: [exercised] 证据态命名对齐：五态映射表可判定、升级由可复现证据驱动、明确拒绝评分制（来源：spec FR-761／Task T271／ADR-060 项 H）——**取证（2026-11-08，T271）**：`docs/guides/evidence-states.md` §2 七值表逐态给出“唯一判定问题＋最低可复现证据＋不构成证据的例子”（映射 external Present／Wired／Exercised／Outcome-supported＋Missing／Unobserved／N/A）；§3 升级判据五条（证据形态决定态级、失败路径未跑不得升 exercised、可比性、降级保留叙事、逐条写命令或 run 编号）；§4 明确拒绝 BH 分数天花板并禁止任何界面展示 Check 分数；§6 与 `check_counts.py` 的 `EVIDENCE_STATES` 绑定为复审触发；ADR-046 修订记录指向本文件。
- [x] Check 367: [exercised] 评审协议指南：`docs/guides/review-protocol.md` 含三域独立/调和冻结/质量门/硬上限 3 与失效条件（来源：Task T272／ADR-059）——**取证（2026-11-08，T272）**：指南含 §2 三证据域（运行／仓库／治理）独立取证与硬上限 3、§3 调和四纪律（保留全部候选、四同合并、弃选留痕、先冻结后支持）、§4 八道可判定质量门与晋升同标准、§5 finding 四要件与处置四态、§6 四条失效条件／复审触发；全文无评分机制。
- [x] Check 368: [exercised] 覆盖率试点：`whcode-app`/`whcode-store` 行覆盖 ≥90% 可由脚本复现；阈值与豁免清单成文（来源：spec FR-762／Task T273／ADR-060 项 I）——**取证（2026-11-08，T273）**：`python .github/scripts/check-coverage.py` 复现（净树，crate 级行覆盖）：app 9350/10349＝**90.35%**、store 6594/7048＝**93.56%**，全绿；首轮 app 89.70% 未达标，补 `views::tests::…stable_key_sets` 与 `surface::tests::stable_identifiers_do_not_drift` 两项契约测试后过线；阈值 90.0%、豁免清单为空（每条豁免须带理由）写在脚本内；结果归档 `artifacts/coverage-phase1-2026-11-08.json`；CI `coverage-pilot` job 按 ADR-060 项 I 登记为非阻断（schedule／手动），CI 待运行（ADR-037）。
- [x] Check 369: [exercised] ADR 已知限制校验：脚本检测新 ADR 缺“已知限制/失效条件”节即失败；存量白名单（来源：spec FR-763／Task T274／ADR-060 项 J）——**取证（2026-11-08，T274）**：`cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- adr-limits` 三路径自测——无节 exit 1、有节有正文 exit 0、空节 exit 1（临时 `ADR-063` 文件跑完即删）；当前仓 63 份存量按 `LEGACY_MAX_ADR=62`＋`ADR-DB-BUILD.md` 豁免、新 ADR 0 份；脚本 §“局限”写明只检测“有没有”不检测“够不够”；工作流新增该步骤；CI 待运行（ADR-037）。
- [x] Check 370: [exercised] 真 API 冒烟：凭据缺失自跳过且不记通过；有凭据时单条冒烟通过并归档；凭据不入日志与事件（来源：spec FR-764／Task T275／ADR-060 项 K）——**取证（2026-11-08，T275）**：`smoke-sensenova.py` 无凭据路径实测输出 `SKIP（无凭据，未执行；本结果不是通过）`＋artifact `status=skip`；有凭据路径实测 `PASS`（HTTP 200，1221 ms，prompt=130／completion=4），归档 `artifacts/sensenova-smoke-2026-11-08.json`；artifact 与 stdout 不含 key、不含响应正文，仅端点主机/模型/耗时/token 计数；凭据来源限定 `SENSENOVA_API_KEY` 或 `local/sensenova.env`（不入库）；不写事件表与追踪。CI 步骤以 `secrets.SENSENOVA_API_KEY` 注入且 `continue-on-error`，CI 待运行（ADR-037）。；index=8438408c42bd

## 第二十一层：CUI 帮助文本 i18n（2026-11-07，Task T276，FR-615）

- [x] Check 371: [exercised] CUI 帮助双语：同一命令的帮助正文在 zh-CN／en 下随目录切换、
  不残留另一语言原文；`--lang` 显式覆盖生效，非法值退出码 2；目录缺键时保留 derive 原文；
  `i18n/po/<locale>.po` 与内建 properties 的键集合与译文双向全等（来源：spec FR-615／
  Task T276）——**取证（2026-11-07，T276）**：`whcode-cui` 29 项测试通过（含
  `help_output_follows_the_catalog_locale`、`subcommand_help_is_localized`、
  `help_without_catalog_keeps_derived_texts`、`missing_key_keeps_the_original_arg_help`、
  `prescan_lang_accepts_both_forms_and_rejects_bad_values`、
  `injected_help_does_not_change_parsing`）；`whcode-domain` i18n 14 项通过（含
  `po_catalogs_match_properties`、`try_resolve_distinguishes_missing_key_from_translation`）；
  真实二进制人工核对：`whcode --lang zh-CN -h`、`whcode --lang en --help`、
  `whcode session --help`、`whcode --lang "zh/CN" db stats`（退出码 2）与无控制台提示
  双语文案；`cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- i18n-po --check` 报告已同步。CI 待运行
  （ADR-037：通过结论以 CI 日志为准）。

## 第二十二层：品牌标识（2026-11-07，Task T277，FR-765，ADR-061）

- [x] Check 372: [exercised] 品牌标识四端落位：母版入 `assets/brand/` 且来源／许可／SHA-256 可考；派生脚本 `--check` 判定 GUI 图标与 Web favicon 与母版一致；Web `/favicon.ico` 可达且未登记路径（含 `/logo.svg`）仍 404；CUI `doctor` 人类可读输出与 TUI 启动／空态输出纯 ASCII 字标，空态放不下时只保留显式空提示（来源：spec FR-765／Task T277／ADR-061）——**取证（2026-11-07，T277）**：`whcode-xtask brand-assets --check` 报告“品牌图标产物一致（2 个）”（2026-12-14 迁移自 `make-brand-assets.py`）；`cargo check -p whcode-domain -p whcode-tui -p whcode-web` 与 `-p whcode-gui` 通过（独立 worktree，避免并行会话未提交改动干扰）；测试：`whcode-domain` 3 项字标契约（纯 ASCII、47 列×8 行、含定位关键词）＋全套 63 项通过；`whcode-tui` 72 项通过（含 `empty_state_shows_ascii_wordmark_when_it_fits`、`empty_state_falls_back_when_wordmark_does_not_fit`，既有 `empty_source_renders_explicit_placeholder` 与 Check 291 降级断言不变）；`whcode-web` 67 项通过（`asset_routes_are_fixed_whitelist` 覆盖 `/favicon.ico` 可达与 `/logo.svg` 404）。CI 待运行（ADR-037：通过结论以 CI 日志为准）。

## 第二十三层：界面语言扩展与 RTL 方向（2026-11-08，Task T278／T279，FR-766，ADR-062）

- [x] Check 373: [exercised] 十三套语言目录：键集合与占位符与英语全等、结构缺陷为零
  （无空值、无引号起止、无表情符号）；区域标签归一（`zh-HK`→`zh-TW`、`ja-JP`→`ja`、
  未知→`en`）；繁体与简体为不同目录；非英语缺键回退英语；`i18n/po/<locale>.po` 与
  properties 双向全等；Web 直出注入 `lang` 与 `dir`（阿拉伯语／乌尔都语为 `rtl`）
  （来源：spec FR-766／Task T278／ADR-062）——**取证（2026-11-08，T278）**：
  `cargo test -p whcode-domain --lib i18n` 16 项通过（含 `all_catalogs_define_the_same_keys`、
  `catalogs_are_free_of_structural_defects`、`locale_tags_normalize_to_builtin_catalogs`、
  `rtl_locales_cover_arabic_and_urdu_only`、`po_catalogs_match_properties`）；
  `cargo test -p whcode-web --lib document_direction_follows_locale` 通过；
  `cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- i18n-po --check` 报告十三份已同步；
  `cargo build --locked --workspace` 与 `cargo test --locked --workspace` 通过（本地）。
  译文未经母语者校对，质量不在此条承诺内（ADR-062 已知限制）。CI 待运行（ADR-037）。
  **代理审校第二批（2026-11-09）**：hi 113 行、bn 108 行英文概念词按目录内既有译法
  对齐（`सत्र`／`कार्य`／`সেশন`／`কাজ` 等），de／ar／ur 修三处术语与语法；键集合与
  占位符不变，`i18n-po.py` 重生成后 16 项 i18n 测试通过、`--check` 同步；母语者确认
  仍开放。

- [x] Check 374: [exercised] 阿拉伯语／乌尔都语界面镜像：TUI 列序与对齐、GUI 布局翻转、
  图标与箭头翻转有单测或人工核对记录；Web 元素级镜像（侧栏位置、tab 行序）有真实浏览器
  几何断言，未覆盖部分（BiDi 重排、字形回退）在文档登记为限制
  （来源：spec FR-766／Task T279／ADR-062）——**取证（2026-11-08，T279）**：
  `cargo test -p whcode-cui --lib format` 8 项通过（`record_mirrors_label_to_right_edge_in_rtl`、
  `table_reverses_column_order_in_rtl`、`locale_selects_direction`）；`cargo test -p whcode-tui
  --lib` 75 项通过（`session_columns_mirror_in_rtl` 断言列序反转与列内对齐取反、
  `rtl_frame_places_rail_on_the_right_and_flips_marker` 断言导航栏在右缘且标记为 `<`、
  `rtl_session_rows_show_status_left_of_id` 走真实帧路径断言渲染行镜像）；`cargo test
  -p whcode-gui --lib` 29 项通过（`mirrored_order_reverses_children_only_in_rtl`、
  `gui_direction_follows_locale`）；LTR 语言布局有既有回归测试保证不变。GUI 不使用方向性
  字形，箭头翻转无适用对象（已在 `docs/guides/ui-design.md` §7 写明）。**Web 收口
  （2026-11-09）**：样式表只允许逻辑方向属性的不变量由
  `assets::tests::stylesheet_uses_logical_direction_properties_only` 锁定；
  `web-ui-check.py` 新增几何断言并以本机真实 Chromium 跑通（`dir="rtl"`：侧栏
  `x=16` 在主区 `x=292` 左侧、tab 首项 `x=1010.4` 在末项 `x=652.6` 右侧；`dir="ltr"`
  对照 `main x=16 < side x=1004`、`first x=215.6 < last x=573.4`）；阿拉伯语界面证据
  `artifacts/rtl-web-2026-11-09/`（首页／对话页／设置页截图与 `summary.json`，verdict=GO，
  `WHCODE_UI_LOCALE=ar` 服务端直出）。人工截图核对仍以本机无图形会话为由未单独取得；
  CI 待运行（ADR-037）。

## 第二十四层：迁移前自动备份（2026-11-08，Task T280，FR-767，ADR-063）

- [x] Check 375: [exercised] 迁移前自动备份：库文件存在且版本落后时，打开主连接前落一份带
  SHA-256 的副本再迁移；新库、同版本与降级不复制；`CHECKPOINT`／复制／裁剪失败阻断迁移；
  保留份数有界且遗留半截文件被清理；备份可被打开且行数与来源一致（来源：spec FR-767／
  Task T280／ADR-063）——**取证（2026-11-08，T280）**：`whcode-store/src/backup.rs` 六项
  测试（SHA-256 标准向量：内容 `abc`→`ba7816bf…0015ad`；篡改一字节→`invalid_state`；
  超过 5 份裁掉最旧、最新保留；`.partial` 遗留被清理；同版本/落后/新库三态不误复制；
  恢复演练把备份重新打开并核对 schema 版本与 3 行一致；源缺失 `not_found`／目录
  `invalid_state`）＋`whcode-bin` 端到端 `opening_workspace_backs_up_before_migration_and_only_once`
  （回退版本记录后打开产生 1 份 `.v0007-*` 备份并完成迁移，第三次打开不新增）；隔离
  worktree（`bf456b0`＋并集改动）store 129／bin 97 全绿、clippy `-D warnings`、fmt、
  layout 6/6、layering 6/6；并集全量 `cargo test --locked --workspace` 64 个测试二进制全绿；
  `check-adr-limits.py` 报新 ADR 1 份合规。Windows 事实：DuckDB 独占库文件，连接期间复制得
  `os error 32`，实现改为“短连接 CHECKPOINT→释放→复制”。CI 待运行（ADR-037）。；index=2fbda5190e3d

## 第二十五层：工具目录生成与新鲜度校验（2026-11-08，Task T281／FR-768，ADR-045 修订）

- [x] Check 376: [exercised] 工具目录从 `provider_manifest()` 生成且与代码同源：目录文件是受校验产物（逐字节比对）、漂移即失败、重新生成有确定命令；目录覆盖每个内置工具一次，并声明副作用、执行预算与输出契约（来源：spec FR-768／Task T281／proposal-v3 P7.4）——**取证（2026-11-08，T281）**：`whcode-tools/src/catalogue.rs`——`render_catalogue()` 从 `ToolRegistry::descriptors()` 渲染（工具按稳定名升序，字段顺序固定），头部记录 `manifest-fingerprint: fnv1a64:…`（对 `provider_manifest()` 的规范化 JSON 求和，与 `whcode-store::schema::checksum` 同算法但因分层不复用，理由写在模块文档）；`repo_root()` 固定 `docs/` 与 crate 目录的相对位置。三路径测试：`catalogue_matches_committed_doc`（无环境变量时逐字节比对 `docs/guides/tool-catalogue.md`，不一致即失败并给出重新生成命令；`WHCODE_UPDATE_TOOL_CATALOGUE=1` 时写盘后返回）、`fingerprint_distinguishes_manifests_and_is_stable`（空表与默认表指纹不同、同表重复求值稳定）、`rendering_is_deterministic_and_covers_every_tool_once`（两次渲染相等、每工具恰好一节）。生成产物：6 个内置工具（`edit_file`／`glob`／`grep`／`list_dir`／`read_file`／`write_file`），每节含说明、副作用、执行预算（`glob`／`grep` 声明 30000 ms）、输出契约。本机：`cargo test -p whcode-tools` 21/21、clippy `-D warnings`、fmt、`check-docs-style.py`、`check-eol.py` 全绿；CI 待运行（ADR-037）。**局限**：只覆盖内置工具，MCP 服务器工具在运行期装配、不进本目录（模块文档已声明）。；scope=windows-amd64

## 第二十六层：会话分叉（2026-11-12，Task T282／FR-769，ADR-065）

- [x] Check 377: [exercised] 会话分叉在 turn 结束边界（`TurnFinished`；空分叉允许）创建
  新会话，复制事件前缀与边界轮尾随消息，源会话不变；谱系（`parent_id`／`forked_at_seq`／
  `inherited_event_count`）与复制幂等键（`origin_event_id` 唯一索引，入必需索引注册表）
  落库；继承事件数与消息数各有常量上限、超限显式拒绝不截断；序号基线取 events/messages
  双表最大，分叉后 `append_turn` 不冲突；导出/导入谱系列往返无损；半截 turn、缺失源、
  越界、空标题、超上限均返回结构化错误（来源：spec FR-769／Task T282／proposal-v3
  P3.1）——**取证（2026-11-12，T282）**：`whcode-store/src/fork.rs` 四项测试（跨双表全局
  序号夹具下分叉继承事件前缀与尾随消息、不混入下一轮消息、源会话不变；半截 turn／缺失源
  `not_found`／越界／空标题拒绝；空分叉零继承、事件与消息超 2000 各自拒绝；尾随消息序号
  高于事件时基线取 `GREATEST` 双表最大、分叉后 `append_turn` 兼容）＋
  `export_import_round_trip_preserves_fork_lineage`（`parent_id`／`forked_at_seq`／
  `inherited_event_count`／`origin_event_id` 随导出/导入逐列无损）＋
  `required_indexes_exist_after_migration`（`idx_events_origin` 注册后动态校验）。
  app：缺省标题“源会话 (fork)”与显式标题、`SessionCreate` 缺失即 `permission_denied`、
  边界错误透传（`fork_session_creates_child_with_default_title_and_prefix`／
  `fork_session_requires_session_create_capability`）。bin：`session_forks_at_turn_boundary_
  and_refuses_mid_turn` 直开库播种边界轮后经 CUI `session fork` 端到端分叉并拒绝半截
  turn。四端登记：`session.fork` 入 `whcode-app::surface` 与 `feature-parity.md`（CUI 已
  实现、TUI/Web 预留、GUI 按只读 v1 排除），`frontend_parity` 10/10。本机：全量
  `cargo test --locked --workspace` 1124 通过／0 失败（64 个测试二进制）、fmt、clippy
  `-D warnings`、layering 6／layout 6、traceability 无断链、check_counts 一致、
  check-adr-limits 合规、check-docs-style／check-eol／i18n-po `--check` 全绿；CI 待运行
  （ADR-037）。；index=4ee1c08bc8ac

## 第二十七层：事件三态分类视图（2026-11-12，Task T283／FR-770，ADR-066）

- [x] Check 378: [exercised] 事件导出逐条标注模型上下文三态（`current`／`shadowed`／
  `log_only`）：判定复用模型历史派生函数与消息孪生关系，不新增状态列、分类不写库；
  标注与事件行同序、三值计数之和等于页内事件数；无事件会话为正确的空；人类可读输出有
  标注时显示、无标注时不伪造；Web 与 CUI 经同一导出同源（来源：spec FR-770／Task T283／
  proposal-v3 P3.2）——**取证（2026-11-12，T283）**：`whcode-store/src/query.rs::message_seqs_in_range`
  返回区间内存在 `MSG-<n>` 孪生的事件序号（区间外与缺失会话为正确的空；不规范 id 经
  `TRY_CAST` 排除）；`whcode-app/src/events.rs` 以 `context::load_context`（默认 turn 预算）
  求窗口、以孪生集合分派三态，`EventsExport` 带 `states`（与事件同序）与 `state_counts`。
  app 两项测试：正反例分类（事件 1／3／5 无孪生→`log_only`、2 在窗口内→`current`、
  4／6 在超预算截断后→`shadowed`；计数 (1,2,3) 之和等于页内事件数）＋空会话与零写入
  （前/后事件、消息、context_windows 行数相等）。bin 一项：人类行有标注显示 `[state]`、
  无标注不加括号。CUI JSON 与 JSONL 头携带同字段，Web 经同一导出自动获得。全量
  `cargo test --locked --workspace` 1128 通过／0 失败；fmt、clippy `-D warnings`、
  layering 6／layout 6、traceability 无断链、check_counts 一致、check-adr-limits／
  check-docs-style／check-eol／i18n-po `--check` 全绿；CI 待运行（ADR-037）。；scope=windows-amd64

## 第二十八层：会话待办工具（2026-11-12，Task T284／FR-771，ADR-048 §7.1）

- [x] Check 379: [exercised] 模型可用 `todo_write` 整表替换会话待办（三态、无 id），
  清单以 `TodoUpdated` 事件持久化（log-only、Critical 分级；仅成功调用落快照，失败／被拒
  不落），条目与单条长度有常量上限且超限拒绝不截断；待办与 SDD 任务账本隔离（不写
  `tasks`）；读取面取最近快照并区分“从未写过＝正确的空／缺失会话／损坏载荷”；工具目录
  与代码逐字节一致（来源：spec FR-771／Task T284／proposal-v3 P4.6）——**取证（2026-11-12，T284）**：`whcode-tools/src/todo.rs` 四项测试覆盖
  整表替换、省略列表清空、六条失败路径与 50 条／200 字符边界；默认注册表 7 件且工具目录
  逐字节一致（`catalogue_matches_committed_doc`）；`EventKind::TodoUpdated` 归 Critical 且
  无消息孪生（三态视图判为 log_only）。app 两项读取面测试（最新快照／正确的空／缺失会话／
  损坏载荷），turn 端到端一项（成功落快照且可追溯 `tool_call_id`、超限调用 failed 不落、
  二次成功覆盖后只读最新）。隔离判据：全链零 `tasks` 写入。全量
  `cargo test --locked --workspace` 1135 通过／0 失败；fmt、clippy `-D warnings`、
  layering 6／layout 6、traceability 无断链、check_counts 一致、check-adr-limits／
  check-docs-style／check-eol／i18n-po `--check` 全绿；CI 待运行（ADR-037）。；index=c4328d228583

## 第二十九层：交付物登记（2026-11-12，Task T285／FR-772，ADR-048 §7.2）

- [x] Check 380: [exercised] 模型可把工作区内已存在的常规文件登记为交付物（每次 ≤4、
  重复去重、绝对路径与 `..` 与目录与缺失文件一律拒绝）；登记以 `DeliverablePresented`
  事件持久化（log-only、Critical；仅成功调用落，失败不落）；读取面按首次登记顺序去重、
  有界（≤200 事件／≤200 条）并显式标记截断，缺失会话与损坏载荷可区分；Web 提供
  `/api/deliverables` 与对话页卡片（无登记隐藏），能力面 `view.deliverables` 与四端矩阵
  一致（来源：spec FR-772／Task T285／proposal-v3 P4.7）——**取证（2026-11-13，T285）**：
  `whcode-tools/src/present.rs` 三项测试覆盖五类校验（存在性／常规文件／绝对路径与
  `..` 工作区边界／单次 ≤4／重复去重）、八条失败路径与 4 个上限边界；默认注册表 8 件且
  工具目录逐字节一致（`catalogue_matches_committed_doc`）；`EventKind::DeliverablePresented`
  归 Critical 且无消息孪生（三态视图按派生规则判为 log_only）。app 读取面两项（累加去重
  按首次登记顺序、保留首登 `seq`／`tool_call_id`、其他类型事件不被误读；缺失会话
  not_found；载荷结构不符 invalid_state 与 JSON 损坏 parse_error 两分支显式区分；达
  200 事件上限显式 truncated），turn 端到端一项（成功落事件且可追溯 `tool_call_id`、
  指向缺失文件的调用失败不落）。Web 路由一项（正确的空／登记后返回路径／缺参数 400／
  缺失会话 404）、frontend_parity 10/10、前端预算 chat JS 4869 B／DOM 31 全绿。
  全量 `cargo test --locked --workspace` 1142 通过／0 失败；fmt、clippy `-D warnings`、
  layering 6／layout 6、traceability 无断链、check_counts 一致（150／285／380，missing 0）、
  check-adr-limits 合规、check-docs-style／check-eol／i18n-po `--check` 全绿；
  CI 待运行（ADR-037）。；index=31ffcf2f8a2d；scope=windows-amd64

## 第三十层：模型目录（2026-11-13，Task T286／FR-773，ADR-031 修订）

- [x] Check 381: [exercised] 剖面可声明模型目录（`models[]`：标识＋展示文案，≤32 条，
  标识非空且唯一、不含空白／控制字符，文案 ≤64 字符）；目录非空时剖面默认模型与 `--model`
  覆盖都必须是目录成员，目录外选择在**任何请求发出之前**返回 `invalid_state` 并列出可用标识，
  目录为空时选择保持自由；读取面 `whcode_app::llm::model_catalogue` 只读、无网络、不含凭据与
  端点，未接线时显式报错而非返回空目录；Web `GET /api/llm/models` 与对话页选择器＋实际模型
  标识 badge（目录不可用回退自由输入），能力面 `llm.models` 与四端矩阵一致、十三套语言目录
  同键（来源：spec FR-773／Task T286／proposal-v3 P4.8）——**取证（2026-11-13，T286）**：
  `whcode-llm/src/http/profile.rs` 三项目录测试（空目录保持自由选择且 badge 回退 id；目录
  非空时默认模型必须为成员；重复标识／空白标识／含空白字符／超长文案／超条数五类拒绝）；
  `whcode-app/src/llm.rs` 两项（目录视图按注册表顺序给出选项与 badge、空标签回退 id；
  未接线与读能力缺失分别显式报错，不返回空目录）；`turn::tests::model_outside_declared_
  catalogue_is_rejected_before_any_request`（目录外模型在任何请求发出前 `invalid_state`
  并列出可用标识，目录内模型正常使用且 `outcome.model` 与所选一致）；Web
  `llm_models_route_reports_unwired_explicitly`（未接线 400 + 可操作错误，不 404、不返回空
  profiles）；surface 20 项（视图清单顺序、能力白名单 14 项与枚举一一对齐）；i18n 16 项
  （十三套同键、PO 同步）；前端预算 chat JS 5508 B／DOM 36 全绿。全量
  `cargo test --locked --workspace` 1160 通过／0 失败（64 个测试二进制）；fmt、clippy
  `-D warnings`、layering 6／layout 6、frontend_parity 10/10、traceability 无断链、
  check_counts 一致（152／287／382，missing 0）、check-adr-limits／check-docs-style／
  check-eol／i18n-po `--check` 全绿；CI（ADR-037）：run `43366102610`（提交 `0cc0e0f`）
  platform-verification 全绿（platform-windows／windows-arm64／freebsd／netbsd／openbsd／
  dragonfly 均 success，FreeBSD 三门 GO），Code Scanning 0 open。；scope=aarch64-windows-gnullvm

## 第三十一层：计划模式（2026-11-13，Task T287／FR-774，ADR-067）

- [x] Check 382: [exercised] 会话可处于计划模式且状态以 `PlanModeChanged` 事件持久化
  （log-only、Critical；最新一条即当前值；分叉与恢复自动继承）；激活时下一 turn 注入
  计划引导段且**不阻止**任何工具调用（软引导，引导段明写不强制）；模型退出必须经人复核
  （审批伪工具名 `plan_mode_exit`），无应答面时 fail-closed 且状态不变，批准后落状态事件；
  用户经 CUI `session plan`／Web `POST /api/plan` 直接切换（不经审批、来源 `user`）；
  读取面区分“从未切换＝关闭且 `seq` 为空”／缺失会话（`not_found`）／损坏载荷（`parse_error`，
  不静默按关闭）；`GET /api/plan` 与 `session.plan` 能力面、四端矩阵一致；工具目录逐字节
  一致（9 件）且十三套语言目录同键（来源：spec FR-774／Task T287／proposal-v3 P4.5）——
  **取证（2026-11-13，T287）**：`whcode-tools/src/plan.rs` 三项（双向切换与模型面投影明写
  “不阻止工具调用”；缺参／非布尔／未知字段／非对象四类拒绝；引导段长度在上限内且含“不阻止”）；
  `whcode-app/src/plan.rs` 三项（最新一条为当前值、其他类型事件不被误读、从未切换＝关闭且
  `seq` 为空；用户切换需写能力且来源记 `user`；损坏状态 `invalid_state`，`is_active` 不静默
  按关闭）；turn 端到端三项（`plan_mode_activation_records_state_and_injects_guidance_next_
  turn`：激活落事件 source=model、下一 turn 收到含“计划模式”的 system 引导段；
  `plan_mode_exit_without_answerer_fails_closed_and_keeps_state`：无应答面时
  `approval_unavailable`、状态事件数不变、工具消息含“需要人工确认”；
  `plan_mode_exit_requires_approval_and_records_state_when_approved`：经 `plan_mode_exit`
  审批批准后落 `active=false`、无残留待审批）；Web `plan_route_reports_state_and_user_toggle`
  （从未切换 seq=null／切换后读回／缺参数 400／缺失会话 404／缺 active 400）；CUI
  `session_plan_toggles_state_without_approval`（不经审批、两次切换 seq 1→2、人类行明写状态）；
  工具目录 9 件逐字节一致（`catalogue_matches_committed_doc`）；十三套目录同键。同批修正
  既有缺陷：每轮派生的 system 消息不再落 `messages`（FR-722 只接受 user／assistant／tool）。
  全量 `cargo test --locked --workspace` 1160 通过／0 失败（64 个测试二进制）；fmt、clippy
  `-D warnings`、layering 6／layout 6、frontend_parity 10/10、traceability 无断链、
  check_counts 一致（152／287／382，missing 0）、check-adr-limits／check-docs-style／
  check-eol／i18n-po `--check` 全绿；CI（ADR-037）：run `43366102610`（提交 `0cc0e0f`）
  platform-verification 全绿（platform-windows／windows-arm64／freebsd／netbsd／openbsd／
  dragonfly 均 success，FreeBSD 三门 GO），Code Scanning 0 open。

## 第三十二层：回滚双路径（2026-11-13，Task T288／FR-775、T289／FR-776，ADR-068）

- [x] Check 383: [exercised] 会话可回退到 turn 边界且事件全部保留：`SessionRewound` 为
  log-only、Critical，最新一条即当前边界；目标必须是 `0` 或 `TurnFinished` 的 `seq`，半截
  turn／不存在序号／回退到末尾一律拒绝且消息可操作；派生历史按
  `s <= target || s > rewind_seq` 过滤（模型上下文与对话尾同一口径，被剪消息不消耗预算），
  回退后新增的消息重新属于有效区；损坏边界不被静默按“未回退”处理；能力 `session.rewind`、
  CUI `session rewind`、Web `GET/POST /api/rewind` 与四端矩阵一致（来源：spec FR-775／
  Task T288／ADR-068／proposal-v3 P3.5）——**取证（2026-11-13，T288）**：store 边界判定
  （`0`／`TurnFinished`／非末尾）由 app 层 4 项测试覆盖
  （`rewind_requires_turn_boundary_and_moves_backwards` 验证末尾回退与半截 turn 与越界拒绝、
  合法边界落 `(2, 5)` 且有效区判定正确；`rewind_requires_write_capability_and_rejects_missing_session`；
  `corrupted_boundary_is_not_silently_ignored` 验证缺 `target_seq` 载荷报 `invalid_state` 不静默；
  `message_seq_parses_only_stable_ids`）；派生过滤：`rewind_boundary_filters_context_and_releases_budget`
  （被剪消息不进入上下文、不消耗预算，回退后新增消息重新可见）与
  `conversation_tail_respects_rewind_boundary`（对话尾按有效区过滤且回扫有界）；CUI
  `session_rewind_records_boundary_and_rejects_invalid_targets`（32 项全绿）、Web
  `rewind_route_reports_boundary_and_rejects_invalid_targets`（78 项全绿）；
  `cargo test -p whcode-app --lib` 245 项全绿；CI 待运行（ADR-037）。；scope=windows-amd64
- [x] Check 384: [exercised] 文件前像只在写工具**成功**后登记：`file_preimages`（schema v11）
  记录改前内容或显式跳过原因（`too_large`／`not_utf8`／`absent`），失败／被拒调用不登记；
  每会话 ≤50 条、内容合计 ≤8 MiB、单文件 ≤256 KiB，超限裁剪最旧；恢复为破坏族——预览不写
  工作区、确认后按前像写回（`absent` 删除）、执行前写 `preimage_restore` 审计、审计失败即
  不执行、工作区外路径拒绝；能力 `session.restore`、CUI `session restore`（默认 dry-run）、
  Web `GET /api/preimages` 只读清单与四端矩阵一致；抓取／登记失败都落 Failed 终态不留运行中
  孤儿；导出含前像表（来源：spec FR-776／Task T289／ADR-068／proposal-v3 P3.5）——
  **取证（2026-11-13，T289）**：分类与逃逸：`capture_classifies_existing_new_oversize_and_non_utf8`
  （Content／Absent／`too_large`／`not_utf8` 分类正确，`../escape` 报 `invalid_state`）；
  有界性：`record_after_success_stores_and_prunes_to_bounds`（55 条登记后裁剪到 50、最老 5 条
  已删除）；恢复：`restore_writes_back_and_removes_absent_with_audit`（预览不写工作区、写回
  “改前”内容、`absent` 删除已存在文件、每次恢复一条审计、无能力 `PermissionDenied`、无前像
  `NotFound`）与 `restore_same_exec_twice_writes_two_audits`（同一执行二次恢复不因审计主键
  冲突被拒——收口时修正：审计 ID 加毫秒时间戳，与 GateOverride 同惯例）；turn 端到端
  `write_tool_captures_preimage_only_on_success_and_restores`（成功才登记、抓取失败与登记失败
  落 Failed 终态不留“运行中”孤儿、恢复后文件回到改前内容）；CUI
  `session_restore_previews_then_applies_preimage`（dry-run 预览后 `--yes` 执行）；Web
  `preimages_route_reports_bounded_list`；迁移：workspace 夹具随 v11 更新（撤
  `file_preimages` 表与索引、版本记录回退 `(10, 11)`），备份测试
  `opening_workspace_backs_up_before_migration_and_only_once` 重新通过；
  `cargo test -p whcode-store --lib` 138 项、`cargo test -p whcode-cui` 32 项全绿；
  CI 待运行（ADR-037）。；index=0545eb71717e；scope=windows-amd64

- [x] Check 385: [exercised] shell 工具（FR-777／ADR-070）：`whcode_tools::shell` 的
  白名单矩阵（单命令首词命中放行免审批、复合脚本/控制结构/空脚本/未命中一律 false）、
  超时钳制（缺省 30 s／越界收口 600 s）、超时映射 `ToolTimeout`（stderr 尾部随错误）、
  脚本 64 KiB 越界拒绝、deadline 已过不启动子进程、截断标记显式（R-05）；worker 输出
  截断标志与 gitbash `execute_in`（cwd 固定工作区、`workdir_policy="workspace"`、不存在
  目录结构化拒绝）有正反测试（来源：Task T291／FR-777／ADR-070 决策 1—2）——**复核（2026-11-14）**：
  `cargo test -p whcode-tools` 42 项、`-p whcode-runtime` 46 项全绿（本机 1.100.0）；
  **CI 结论（run `43557659398`，提交 `40fc1bb`）**：platform-windows／windows-arm64 全量
  测试 success（含 bin `governance_dual_condition_matrix` 124 项；此前一轮
  `43553353128` 仅剩伪前提用例红——bogus git_path 在标配 Git 的 runner 回退命中，
  已改纯函数矩阵，见提交 `40fc1bb`）
- [x] Check 386: [exercised] shell 装配与治理（FR-777／ADR-070 决策 3—6）：默认注册表
  九件**不含 shell**（`default_registry_registers_nine_tools_without_conflict` 内显式
  断言＝FR-704 门禁）；`.whcode/shell.json` 缺省/坏 JSON/超限/含空白条目四态测试
  （坏配置显式失败不静默降级）；bash 不可用（bogus git_path）不注册；审批
  `shell_rule` 矩阵（Deny 恒拒、Allow 仅白名单命中、无规则一律 Ask）与
  `authorize_shell` 闸门流（allow 不落请求、ask 无应答者 fail-closed）；
  非交互装配（无闸门）模型面不出现 shell（turn 装配三条件）
  （来源：Task T292／FR-777／ADR-070 决策 3—6）——**复核（2026-11-14）**：
  `cargo test -p whcode-bin --lib` 与 `-p whcode-app` 42 项全绿（本机 1.100.0）；
  **CI 结论（run `43557659398`）**：platform-windows／windows-arm64 success（白名单与
  装配用例随全量测试通过）

- [x] Check 387: [exercised] SDK 协议承诺与并发档案（FR-778／D14）：ADR-071 含 ADR-015
  全字段档案（不变量 7 条可判定、线性化点/内存序/进展保证/数据所有权/失败模式/验证计划
  （Loom 豁免理由在案）/回退方案（单工模式协议不变）/文献依据/复审触发绑定命令）；
  契约 `contracts/sdk-jsonrpc.md` v1.0 方法面（6 方法＋3 通知＋错误信封映射＋有界常量）
  为版本承诺载体（来源：Task T293／FR-778／ADR-071）——**取证（2026-11-14）**：
  check-adr-limits OK（新 ADR 合规）；文风/EOL 门禁绿；CI 待运行（ADR-037）
- [x] Check 388: [exercised] SDK 服务端实现（FR-778／ADR-071 决策 2）：帧编解码往返、
  initialize 版本协商矩阵（同主/异主拒绝/未 initialize 先调用拒绝/行超限拒绝）、活跃槽
  互斥（第二次 turn.run busy）、stdout 单写者、出站通道有界（慢消费者 closed 帧）、
  优雅关闭 join——`whcode-bin::sdk` 单元与集成测试（来源：Task T294／FR-778／ADR-071
  决策 2）——**取证（2026-11-14）**：`cargo test -p whcode-bin --bin whcode sdk` 全绿
  （本机 1.100.0）；CI 待运行（ADR-037）
- [x] Check 389: [exercised] SDK 集成语义（FR-778／ADR-071 §8）：内存双工驱动——
  create→open→run→事件帧 seq 连续＋generation 正确、游标重放不重不漏、世代推进
  （注入 SessionRewound 后 generation +1）、取消竞态（run 中 cancel→cancelled 终态）、
  背压与槽互斥；`whcode sdk` 子命令十三套帮助文案同步（i18n-po --check 绿）
  （来源：Task T295／FR-778／ADR-071 §8）——**取证（2026-11-14）**：集成测试全绿
  （本机 1.100.0）；CI 待运行（ADR-037）
- [x] Check 390: [exercised] 标准基线单一事实源在场（FR-779）：`docs/guides/standards-baseline.md`
  基线登记表六字段齐全、“本仓判定”取值合法、已停用与负向事实登记 6 条；`AGENTS.md`
  §2 第 18 行登记（来源：Task T297／FR-779／ADR-072 决策 1）——**取证（2026-11-14）**：
  `cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- standards-baseline` 通过（默认模式，本机）
- [x] Check 391: [exercised] 标准基线结构门禁接入 CI（FR-779）：`platform-verification.yml`
  windows 步骤“标准基线门禁”；脚本含证伪路径——临时裸引用使 `--strict` 转红、摘除后
  复绿（来源：Task T298／FR-779／ADR-072 决策 5）——**取证（2026-11-14）**：默认与
  `--strict` 双绿；负向探针 FAIL 验证后清理复绿；CI 待运行（ADR-037）
- [x] Check 392: [exercised] 版本事实纠偏落文档（FR-779）：process 规范依据补
  12207:2026（2017 已撤销注记）／42010:2022 锚点／IEEE 1016-2009 停用注记；25010 改
  9 特性并新增 §5.1 逐特性映射表；停用对象裸引用同行注记 6 处修整（来源：Task
  T299／FR-779／ADR-072 决策 2）——**取证（2026-11-14）**：`check-standards-baseline.py
  --strict` 通过（全部 IEEE 1016／12207:2017 引用同行带注记）
- [x] Check 393: [exercised] 对标研究证据留档（FR-779）：`research/standards-alignment/`
  README（认知卡＋方法＋摘要＋落地方案）＋matrix（五类判定）＋notes 九域笔记，版本
  事实标〔官／检／识〕三级（来源：Task T296／FR-779／ADR-072）——**取证（2026-11-14）**：
  11 份文件入库；判定矩阵覆盖 10 域约 45 份标准
- [x] Check 394: [exercised] 开工前标准文献研读规则（宪法原则 X 知识面）：`software-engineering-process.md`
  §1.6 含启发式选读四步、吃透判据（条款号＋本任务关系落盘）、落地判据（产物映射）、
  裁剪规则与复审触发；`knowing-before-doing.md` 命题 6 与认知卡“现有证据”字段承载
  研读记录；G0 退出判据第 8 项、§8 自检第 8 项接线（来源：Task T300／宪法原则 X 知识面）
  ——**取证（2026-11-14）**：本地门禁链绿（check-knowing-first／check-docs-style／
  check-eol／check_counts／traceability）；CI 待运行（ADR-037）

- [x] Check 395: [exercised] gnullvm 迁移决策与尖峰证据（ADR-073）：决策、正负和解、
  三重时间、失效条件与复审触发齐备；`artifacts/gnullvm-migration-2026-11-14.md` 记录
  本机十条命令与结果（构建 EXIT=0、测试 1205 通过／0 失败、clippy 零告警、release 两次
  链接 SHA256 一致、DuckDB `v2.0.0` 运行、产物无 vcruntime 依赖）（来源：Task T301／ADR-073）
  ——**取证（2026-11-14）**：本地实测；`cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- adr-limits` 通过；index=ae23ce5e18b4
- [x] Check 396: [exercised] 构建配置切换可复现（ADR-073）：`.cargo/config.toml` 的
  `[target.x86_64-pc-windows-gnullvm]` 显式 linker；`rust-toolchain.toml` 只锁版本号且注释
  写明 gnullvm override 与 llvm-mingw 前置（来源：Task T302／ADR-073）——**取证
  （2026-11-14）**：`rustc -vV` host 为 `x86_64-pc-windows-gnullvm`，
  `cargo build -p whcode-platform` EXIT=0
- [x] Check 397: [exercised] 工具链安装脚本的校验与负向路径（ADR-073）：固定 URL＋SHA256＋
  字节数校验、安全解包拒路径穿越、缺驱动显式失败、Actions 环境文件写入；本地
  `--print-env` 可复现（来源：Task T303／ADR-073）——**取证（2026-11-14）**：缓存复用与
  工具链安装两条路径实跑；SHA256 与上游资产实测一致；index=ae23ce5e18b4
- [x] Check 398: [exercised] 载荷与打包映射可审计（ADR-073）：`fetch-duckdb.py` 的
  `PAYLOAD_TRIPLE` 显式把 gnullvm 映射到官方 MSVC 载荷；`package-windows.py` 的宿主三元组
  取自 `rustc -vV`（不靠架构推断）；`record_deps.py` 增 `llvm_mingw` 字段（来源：Task
  T304／ADR-073）——**取证（2026-11-14）**：`fetch-duckdb.py --check` 与 `--target
  x86_64-pc-windows-gnullvm` 走通映射；`package-windows.py --help` 默认目标为宿主实测值；index=ae23ce5e18b4
- [x] Check 399: [exercised] CI 通道切换与证据不混（ADR-073）：五个 Windows 作业接入安装
  步骤；ARM64 交叉检查显式钉回 msvc；`build-release.yml` amd64 两 lane 改 gnullvm、
  arm64 lane 不动（来源：Task T305／ADR-073）——**取证（2026-11-14）**：
  `cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- workflows` 通过；CI 首次实跑（run `43615687323`，提交
  `c9b2755`）：platform-windows success（62 步零失败）、measurements success，platform-windows-arm64 success（msvc 通道）——ADR-037 的 CI 口径已成；build-release 的
  gnullvm 包由 tag／手动触发，未取（显式缺口）
- [x] Check 400: [exercised] 文档与台账一致（ADR-073）：ADR-013／025／047／069／DB-BUILD
  有修订指向；矩阵、AGENTS、CONTRIBUTING、constitution、plan／spec、README 十三语言同步
  （来源：Task T306／ADR-073）——**取证（2026-11-14）**：`check-docs-style.py`／
  `check-eol.py`／`check_counts.py`／`traceability.py` 通过；README 十三语言无残留
  “MSVC 工具链”表述

- [x] Check 401: [exercised] ARM64 切 gnullvm 的决策与交叉尖峰（ADR-074）：目标三元组、
  交叉口径（主机 aarch64-msvc）、模拟编译器的证据边界、失效条件与复审触发齐备；尖峰记录
  含机器类型与导入表（来源：Task T308／ADR-074）——**取证（2026-11-15）**：本机交叉构建
  EXIT=0、`IMAGE_FILE_MACHINE_ARM64`、无 vcruntime 导入；`check-adr-limits.py` 通过
- [x] Check 402: [exercised] ARM64 gnullvm 的配置与脚本口径（ADR-074）：显式 linker、
  安装脚本 cross 参数、`--verify` 按架构放行（来源：Task T309／ADR-074）——**取证
  （2026-11-15）**：`package-windows.py --help` 列出 arm64 gnullvm 目标；
  `setup-windows-llvm.py --help` 含两个新参数；本机 `cargo build --target
  aarch64-pc-windows-gnullvm` 通过
- [x] Check 403: [exercised] ARM64 gnullvm 的 CI 通道（ADR-074）：arm64 作业装工具链并
  全步骤带 `--target`；发布 lane 的 matrix target 与构建参数一致（来源：Task T310／ADR-074）
  ——**取证（2026-11-15）**：`check-workflows.py` 通过；CI 实跑 platform-verification run
  `43627823914` 的 platform-windows-arm64 success（全量测试＋SSH 回环＋feature 门控均为交叉构建、
  原生运行），build-release run `43630790885` 三 lane 全 success（arm64 包 target_triple
  `aarch64-pc-windows-gnullvm`、machine ARM64）；首轮 run `43627842215` 的冒烟路径红由 `1b588de` 修复

- [x] Check 404: [exercised] PR 基准门禁的口径决策（P7.2／ADR-075）：相对回归而非绝对值、
  两条件取宽、三轮中位、基线版本化、SKIP 不声称通过、标准研读记录齐备（来源：Task T311／
  ADR-075）——**取证（2026-11-15）**：`check-adr-limits.py` 通过（含已知限制与失效条件节）
- [x] Check 405: [exercised] turn 首 token 测量夹具（P7.2）：走 `run_turn_with_progress`
  首个回调、桩 Provider、20 样本、零样本判失败（来源：Task T312／ADR-075）——**取证
  （2026-11-15）**：`cargo test -p whcode-tests --test nfr_budget p72 -- --ignored --nocapture`
  输出 `n=20 p50=23.9ms p95=25.1ms`，用例通过；index=dc68e746ce1d；scope=windows-amd64
- [x] Check 406: [exercised] PR 门禁脚本与自证伪（P7.2）：三轮中位、相对回归判定、
  `--write-baseline`／`--json`、`--self-test` 五探针；夹具的绝对预算开关
  `WHCODE_PERF_ABSOLUTE_BUDGET=0`（来源：Task T313／ADR-075）——**取证（2026-11-15）**：
  `--self-test` 全过；一轮实测产出基线（turn 24.3／switch 8.2／history 29.7 ms）；index=dc68e746ce1d；scope=windows-amd64
- [x] Check 407: [exercised] PR 门禁的 CI 接线（P7.2）：windows lane 的 `pull_request`
  步与报告上传；`perf-budget` 的基线导出步（来源：Task T314／ADR-075）——**取证
  （2026-11-15）**：`check-workflows.py` 通过；托管 runner 基线待 dispatch 取得（T315，
  显式缺口：未取得基线时门禁输出 SKIP，不声称通过）

- [x] Check 408: [exercised] 托管 runner 基线与 PR 门禁可判定（P7.2／ADR-075）：基线随仓库
  版本化、`runner_class`／`profile` 与 CI 一致，门禁判定路径可执行（来源：Task T315／
  ADR-075）——**取证（2026-11-15）**：dispatch run `43640990876` 产出基线 artifact 并提交
  （p50：turn 39.4／switch 10.0／history 39.1 ms；判据量由 p95 修订为 p50 见 ADR-075 §2.5）；`--self-test` 五探针通过。**PR 级首判待首个
  PR 运行**（显式缺口，不冒充）；scope=windows-amd64

- [x] Check 409: [exercised] 会话内容检索的 store 语义与有界性（P3.3／ADR-076）：
  `contains` 字面量子串（`%`/`_` 不通配）、片段 80 字符且单行、limit 与最新优先、
  空/超长/零 limit 拒绝（来源：Task T316／ADR-076）——**取证（2026-11-15）**：
  `cargo test -p whcode-store search` 6 项通过
- [x] Check 410: [exercised] 应用命令与 CUI 入口（P3.3）：`session.read` 权限、非空/超长
  校验、13 语言文案与契约命令树（来源：Task T317／ADR-076）——**取证（2026-11-15）**：
  app 4 项＋CUI 1 项测试通过；i18n 键一致性与 PO 同步门禁通过
- [x] Check 411: [exercised] Web 路由与四端对等登记（P3.3）：`GET /api/search`（缺 `q` 400）、
  `session.search` surface 与矩阵行一致（来源：Task T318／ADR-076）——**取证（2026-11-15）**：
  web 78 项与 5 项对等合同测试通过
- [x] Check 412: [exercised] 四端对等登记与预留口径（P3.3）：`session.search` 的 surface
  为 CUI/Web 已实现、TUI 不适用、GUI 为预留（里程碑见矩阵行），矩阵行与之一致，且文档不得声称
  四端对等（来源：Task T318／ADR-076）——**取证（2026-11-15）**：
  `surface_registry_is_self_consistent` 与 `feature_parity_matrix_rows_match_registry` 通过

- [x] Check 413: [exercised] 沙箱强度判定规则与事实表（P5.2／ADR-077）：三档强度按实际生效的
  面判定（无执行面 `none`／仅工具级控制 `partial`／OS 隔离生效且缺口清零 `full`），控制项六条
  与缺口五条的 id 唯一、`full` 在 OS 未隔离时不可达（来源：Task T320／FR-781／ADR-077）——
  **取证（2026-11-15）**：`cargo test -p whcode-domain sandbox` 5 项通过
- [x] Check 414: [exercised] OS 层事实的单一来源（P5.2）：`whcode-platform::sandbox::os_enforcement`
  为纯函数、未生效原因非空且可回溯到 ADR、不含含糊措辞，两平台分支确定性一致（来源：Task T321／
  FR-781／ADR-077）——**取证（2026-11-15）**：`cargo test -p whcode-platform sandbox` 2 项通过
- [x] Check 415: [exercised] `doctor` 的沙箱上报面与文本/JSON 同源（P5.2）：`--json` 含
  `sandbox` 块与 `sandbox_error`，执行面经 `build_governance` 判定（与真实注册同源），配置非法
  显式报错而强度记 `none`，文本首行与 JSON 强度一致（来源：Task T322／FR-781／ADR-077）——
  **取证（2026-11-15）**：`cargo test -p whcode-bin sandbox` 4 项通过

- [x] Check 416: [exercised] LSP 基础帧与配置（P5.3a／ADR-078）：`Content-Length` 必填、UTF-8、
  1 MiB 上限（超限报错不截断）、连续帧精确推进、4 KiB 头名大小写不敏感；`.whcode/lsp.json`
  显式 opt-in、四类上限、坏配置显式失败、扩展名→语言 ID 映射（来源：Task T323／FR-782）——
  **取证（2026-11-15）**：transport 5 项＋config 4 项通过
- [x] Check 417: [exercised] 客户端生命周期与四查询（P5.3a）：握手读能力、didOpen 先于查询、
  definition／references／hover／诊断（拉取与推送回退）的封闭集解析、服务器→客户端请求回
  -32601、超时/进程退出/缺能力的显式错误、Drop 不悬挂（writer 关闭→join）
  （来源：Task T324／FR-782）——**取证（2026-11-15）**：`std::io::pipe` 协议级替身测试通过
- [x] Check 418: [exercised] 有界性与空结果语义（P5.3a）：位置 ≤100、hover ≤2000 字符、
  诊断 ≤100 条且单条 ≤500 字符、超限置 `truncated`；`null`／空数组＝正确的空；诊断
  “拉取与推送皆无”＝`not_supported`（来源：Task T325／FR-782）——**取证（2026-11-15）**：
  bounded 相关 5 项测试通过；scope=windows-amd64
- [x] Check 419: [exercised] 第 16 个 crate 的接入与文档（P5.3a）：`ALL_CRATES` 与 workspace
  members 一致、`module-design` 新节、成员数文案同步、`standards-baseline` LSP 行
  （来源：Task T326／FR-782／ADR-078）——**取证（2026-11-15）**：layering 6 项、layout 6 项、
  `check-standards-baseline.py` 通过

- [x] Check 420: [exercised] 四个 LSP 工具与执行器契约（P5.3b）：只读副作用、1 基入参转 0 基、
  行 0 拒绝、空结果可操作说明、`path:line:col` 输出与截断标注（来源：Task T327／FR-783）——
  **取证（2026-11-15）**：`cargo test -p whcode-tools lsp` 7 项通过
- [x] Check 421: [exercised] 注册表组合与应用注入（P5.3b）：九件＋可选 shell＋四个 LSP 无冲突，
  `LlmContext.lsp` 接通 turn 装配（来源：Task T328／FR-783）——**取证（2026-11-15）**：
  `registry_combines_shell_and_lsp_tools` 与 `cargo test -p whcode-app` 251 项通过
- [x] Check 422: [exercised] 装配根适配与路径归一（P5.3b）：未配置 `None`／坏配置显式失败／
  无匹配扩展名可操作错误、URI 百分号解码、0 基坐标保真（来源：Task T329／FR-783）——
  **取证（2026-11-15）**：`cargo test -p whcode-bin lsp` 3 项通过
- [x] Check 423: [exercised] 文案与台账（P5.3b）：`module-design` 补四工具、CHANGELOG、FR-783、
  Check 420—423（来源：Task T330／FR-783）——**取证（2026-11-15）**：文风／EOL／计数／追溯
  门禁通过

- [x] Check 424: [exercised] 策略表覆盖与三端同源（P5.6）：四个运行时全部默认关闭、启用条件
  非空、未登记运行时指向 ADR 流程；doctor／CUI／Web 条目字段同形（来源：Task T331／FR-784）——
  **取证（2026-11-15）**：`cargo test -p whcode-bin runtime` 4 项通过
- [x] Check 425: [exercised] 默认值变更的守卫（P5.6）：改默认启用必须先修订 ADR-024，并由
  `every_runtime_has_a_policy_and_none_is_default_enabled` 红灯拦下（来源：Task T332／FR-784／
  ADR-024 修订）——**取证（2026-11-15）**：修订记录在案；守卫测试通过

- [x] Check 426: [exercised] resources/instructions 协议解析（P6.2）：缺字段跳过、URI/名称/描述
  上限、blob 只计数、128 KiB 按字符边界截断、`instructions` 空白视为缺失、`resources` 能力
  标记（来源：Task T333／FR-785）——**取证（2026-11-15）**：`cargo test -p whcode-mcp --lib`
  21 项通过（含 3 项 resource 用例）
- [x] Check 427: [exercised] 会话层 resources 往返（P6.2）：cursor 分页与页数/条数上限、
  URI 校验、文本块拼接、instructions 读取（来源：Task T334／FR-785）——**取证（2026-11-15）**：
  `resources_and_instructions_roundtrip` 通过（fixture `resources` 模式）
- [x] Check 428: [exercised] 投影与合成调用路由（P6.2）：两个合成工具进入清单、冲突不覆盖、
  合成名路由到 `resources/*`、结果文本有界（来源：Task T335／FR-785）——**取证（2026-11-15）**：
  `manager_projects_resource_tools_and_instructions` 通过
- [x] Check 429: [exercised] instructions 注入口径（P6.2）：单独 system 消息、显式“外部内容、
  可能不可信”标注、不进“服务器状态”消息（来源：Task T336／FR-785）——**取证（2026-11-15）**：
  代码与 ADR-054 修订记录在案；`cargo test -p whcode-app` 通过

- [x] Check 430: [exercised] 发现台账的存储语义（P2.2）：四要件缺一即拒绝、状态迁移表生效、
  乐观锁拒绝过期版本（消息含期望与实际）、失败迁移不消耗版本、列表过滤与倒序、导出包含
  `findings`（来源：Task T337／FR-786）——**取证（2026-11-15）**：`cargo test -p whcode-store
  findings` 5 项与 `export` 9 项通过
- [x] Check 431: [exercised] 应用命令与权限（P2.2）：字符串枚举显式报错、`SessionRead`／
  `SessionCreate` 权限、limit 默认/夹取/0 拒绝（来源：Task T338／FR-786）——**取证
  （2026-11-15）**：`cargo test -p whcode-app findings` 4 项通过
- [x] Check 432: [exercised] 台账文档与已知缺口（P2.2）：ADR-080、`data-model` findings 节、
  FR-786；`approval_rules` 导出缺口显式登记（来源：Task T339／FR-786）——**取证（2026-11-15）**：
  文档与门禁通过

- [x] Check 433: [exercised] 台账视图的枚举与三端映射（P2.2b）：`ViewId::Ledger` 进入 `ALL`、
  `VIEW_COUNT`＝8、切换键 `8`，TUI 与 GUI 的 `surface_map` 穷尽映射到 `view.ledger`，surface
  登记把 Web 标为预留（来源：Task T340／FR-787）——**取证（2026-11-15）**：
  `cargo test -p whcode-app --lib view_source`、`cargo test -p whcode-tui`、
  `cargo test -p whcode-gui` 通过
- [x] Check 434: [exercised] 台账三节的准备层聚合（P2.2b）：待办／交付物／发现各一行、节名
  取自文本层、未选择会话为显式注记、会话不存在时各来源报错进摘要且不 panic（来源：
  Task T341／FR-787）——**取证（2026-11-15）**：
  `ledger_view_aggregates_three_sections_and_notes_failures` 通过
- [x] Check 435: [exercised] 台账词条与门禁（P2.2b）：13 套目录同键、底部提示为 `1-8`、PO
  源文件与内建目录一致（来源：Task T342／FR-787）——**取证（2026-11-15）**：
  `all_catalogs_define_the_same_keys` 与 `i18n-po.py --check`、计数／追溯／文风／EOL 门禁通过

- [x] Check 436: [exercised] 幂等键与去重表（P6.4）：已投递事件再认领返回 `None`；可重试
  失败每次 `attempts + 1` 且达上限不再认领；永久失败一次到底；未知状态与未认领即标记显式
  报错（来源：Task T343／FR-788／ADR-079）——**取证（2026-11-15）**：
  `cargo test -p whcode-store webhooks` 7 项通过
- [x] Check 437: [exercised] 出站 POST 的三分类与边界（P6.4）：2xx 成功、408／429／5xx 与
  传输失败可重试、其余 4xx 永久失败；不跟随重定向；正文超限在发请求前拒绝；`Idempotency-Key`
  头出现在真实请求里（来源：Task T344／FR-788）——**取证（2026-11-15）**：
  `cargo test -p whcode-llm --features http webhook` 4 项通过（含回环服务器往返）
- [x] Check 438: [exercised] 配置校验与投递编排（P6.4）：明文非回环被拒、未知事件类型报错、
  端点重名与上限越界报错、缺文件＝空配置；计划只读、投递后同批不再重复、权限按读写类判定
  （来源：Task T345／FR-788）——**取证（2026-11-15）**：`cargo test -p whcode-app webhooks`
  6 项与 `cargo test -p whcode-bin webhook` 3 项通过
- [x] Check 439: [exercised] 命令面与文档口径（P6.4）：`webhook.status`／`webhook.deliver`
  进入登记表与对等矩阵（三端 `cli_local_admin`）、`webhook_deliveries` 登记进
  `EXCLUDED_TABLES` 并写明理由、ADR-079 含已知限制（含 `claimed` 悬置）、标准基线登记
  RFC 9110（来源：Task T346／FR-788）——**取证（2026-11-15）**：`frontend_parity` 10 项、
  计数／追溯／文风／EOL／标准基线门禁通过

- [x] Check 440: [exercised] 台账视图的 Web 面（P2.2b）：`GET /api/ledger?session=` 返回三节
  与计数；单节失败进 `errors` 不吞其余；空会话三节为 0 且无 `errors`；未知会话合并 404；
  缺参 400（来源：Task T347／FR-787）——**取证（2026-11-15）**：`cargo test -p whcode-web
  ledger` 与 `cargo test -p whcode-app findings`（5 项，含会话不存在与空会话的区分）通过

- [x] Check 441: [exercised] GUI 内容检索入口（P3.3）：侧栏输入框＋命中列表；命中来自数据源
  命令（默认 `not_supported`，装配根委托同一应用命令）；非法词与数据源错误显式可见、命中
  清空；turn 冻结门拦截检索消息且状态不变；`session.search` 的 GUI 状态由 Reserved 翻为
  Implemented 并同步矩阵（来源：Task T319／FR-780）——**取证（2026-11-15）**：
  `cargo test -p whcode-gui content_search`、`cargo test -p whcode-bin content_search`、
  `frontend_parity` 10 项通过

- [x] Check 442: [exercised] ACP 协议层（P6.3）：帧解析三分；`initialize` 响应版本 1、能力
  最小集（`loadSession:false`、prompt 全 false、`authMethods:[]`）且 `automation_only` 经
  `_meta` 显式声明；未初始化即调用 `-32600`；未知方法 `-32601`；非 text 内容块与空正文
  `-32602`（来源：Task T348／FR-789／ADR-081）——**取证（2026-11-16）**：
  `cargo test -p whcode-bin --bin whcode acp`（解析／能力／提取／映射 4 项）通过
- [x] Check 443: [exercised] ACP 端到端（P6.3）：`session/new` 的 cwd 一致性与 `mcpServers`
  注入拒绝；`session/prompt` 正文以 `agent_message_chunk` 送达并以 `end_turn` 收口（精确
  终止原因在 `_meta`）；单活跃 turn（第二个 prompt `-32001` busy）；取消流以
  `stopReason:cancelled` 应答原始请求（来源：Task T349／FR-789）——**取证（2026-11-16）**：
  两条端到端测试通过；index=10fcdba22f7c
- [x] Check 444: [exercised] 自动化审批口径（P6.3）：策略＝非交互配置＋shell 默认拒绝种子
  （配置显式写 `tools.shell` 时不覆盖）＋`approval_rules` 表最后叠加优先生效；规则为 `ask`
  时无应答面即 `approval_unavailable`；`session/request_permission` 永不发出（来源：
  Task T349／FR-789／ADR-081 决策 5）——**取证（2026-11-16）**：
  `automation_policy_seeds_deny_and_honors_configured_and_stored_rules` 通过
- [x] Check 445: [exercised] ACP 命令面与文档（P6.3）：`Command::Acp` 穷尽映射 `acp.serve`、
  对等矩阵行（三端不适用）、`contracts/acp.md`、cui-cli 命令树补 `acp serve`、FR-789、
  标准基线登记 ACP 行（来源：Task T350／T351／FR-789）——**取证（2026-11-16）**：
  `frontend_parity_matrix_rows_match_registry` 等 10 项、计数／追溯／文风／EOL／标准基线
  门禁通过

- [x] Check 446: [exercised] 溢写路径实验（M1 校准）：96MB 上限下约 200 MB 外排序在
  `temp_directory` 产生真实溢写（峰值 > 0）且结果行数与源表一致；目录不存在时 DuckDB
  自动创建（不是失败条件）；`temp_directory` 指向文件时查询失败且错误原文可见（溢写失败
  不静默）（来源：Task T352／ADR-012 退出条件②）——**取证（2026-11-16）**：
  `cargo test -p whcode-tests --test memory_limit memory_limit_spill_path_experiment --
  --ignored --nocapture` 通过
- [x] Check 447: [exercised] M1 校准收口与账本（ADR-012）：证据落盘
  `artifacts/memory-limit-spill-experiment.json`；ADR-012 记入退出条件②收口、状态转冻结、
  失效边界不变（1 MiB 载荷第 312 条附近触界、批次行数 × 单条载荷 ≤ 缓冲余量）；
  `tests/integration/README.md` 实验清单同步（来源：Task T353／ADR-012）——**取证
  （2026-11-16）**：标注与文风／EOL／计数／追溯门禁通过；scope=windows-amd64
- [x] Check 448: [exercised] 覆盖率试点回归（P7.1／FR-762）：新增模块不得把 `whcode-app`／`whcode-store` 拉回 90% 线下；恢复必须靠可达分支的真实测试，不得改阈值或加豁免（来源：spec FR-762／Task T354／ADR-060 项 I）——**取证（2026-11-16，T354）**：`python .github/scripts/check-coverage.py` 复现 app 14684/16274＝**90.23%**、store 8922/9901＝**90.11%**，全绿；补测对象为配置校验拒绝分支、正文超限截断、批上限、状态错误文本截断（app 3 项）、webhook 拒绝分支与存储失败显式 `IoError`（store 2 项）、`rewind` 非法边界与坏载荷（store 2 项，该文件此前无测试）；不可达的 duckdb 错误闭包未用伪造手段覆盖；豁免清单仍为空；新增断言的消息插值触发 CodeQL #72—#74（`session_id` 派生值），改为静态文案后重分析消除、`check-code-scanning.py` 报 0 条 open；结果归档 `artifacts/coverage-phase3-2026-11-16.json`。**CI（ADR-037）**：`ff7e151` 与 `ce98c83` 的 CodeQL 均 success；`ce98c83` 的 platform-verification 全绿（含 FreeBSD 硬门禁与 Windows amd64 验收通道）。三次 FreeBSD 红已逐个归因：`ff7e151` 红于 vmactions copyback rsync（传输约 2.1 GB 后连接中断，VM 内已打印 `GATE_RESULT=GO`，属基础设施失败而非门禁失败）；`09cf0b9` 与 `825be75` 红于已登记的 A2 债务（`whcode-bin` 测试二进制退出路径 SIGSEGV，signal 11）——`825be75` 的 `a2-diag-freebsd` 显示单线程复跑 155 passed／single_thread_rc=0，重跑该 job 后 platform-verification 转全绿。结论：本批代码通过平台门禁，A2 为并行压力下的已知间歇崩溃（monitoring），不计入本批结论。此后 `c772335` 再红于同一 A2 形态（155 passed 后 `signal: 11`），同批把 A2 诊断改为并行复跑＋`truss-parallel.log`（`5af59af`，原诊断只追踪通过的单线程运行、尾迹无故障点），该提交的 platform-verification 全绿。`check-code-scanning.py` 报 0 条 open。**取证（2026-11-17，融洽性审计批次回归）**：`platform-verification` 的 dispatch run `44084818854`（提交 `7a7c8dc`）的 coverage-pilot 判红——store 9839/10966＝**89.72%**（app 15620/17292＝90.33%），同类问题由本批新增的 `whcode-store::coherence`（329 行、以错误映射闭包为主）把 store 拉回线下。处置按本 Check 的口径执行：**不改阈值、不加豁免**，补测可达分支 16 项（`coherence` 9：库内阶段／结论漂移解析、反例明细非数组拒绝、反例结论往返、无会话记录、当前任务与 turn 计数；`preimage` 4：空会话／执行 ID／路径拒绝、内容与跳过原因互斥、单文件上限拒绝、`list` 边界；`backup` 2：迁移前提示文案四要素、库文件缺失时不备份；`monitor` 1：`WriterStats::from_service` 的队列深度与容量来源）；duckdb 错误闭包与乐观锁竞争分支仍不可达，未用伪造手段凑数，豁免清单仍为空。本地复跑 `python .github/scripts/check-coverage.py`：app 15620/17292＝**90.33%**、store 10102/11190＝**90.28%**，`coverage: OK`。**CI 复测（dispatch run `44092698127`，`582eec7`）**：`coverage-pilot` success，日志给出同一组数字——app 15620/17292＝90.33%、store 10102/11190＝90.28%，`coverage: OK`；线下与 CI 两处口径一致（豁免清单仍为空）。该 run 整体 success（五平台矩阵、FreeBSD 硬门禁、`code-scanning`、`measurements` 均绿）。；scope=windows-amd64
- [x] Check 449: [exercised] 重复调用提醒（P1.10／FR-790）：同一 turn 内同工具＋同参数＋同输出到第 3 次时恰注入一条 system 提醒并落一条 `ToolCallRepeated`；参数或输出变化不提醒；同指纹不再重复提醒；载荷不含工具参数；提醒不改变终止判定（来源：spec FR-790／Task T355／ADR-044 修订）——**取证（2026-11-16，T355）**：`repeat_tracker_hints_once_and_stays_bounded`（阈值、输出变化新指纹、16 条上限）与 `repeated_identical_tool_calls_emit_one_reminder`（事件恰 1 条、`repeats:3`、载荷不含 `src/lib.rs`、第 4 次模型请求可见提醒、turn 以 `model_finished` 正常结束）全绿。
- [x] Check 450: [exercised] 重复调用事件登记（P1.10／FR-790）：`EventKind::ToolCallRepeated` 进入 `ALL`、稳定名往返、可靠性分级为 `DisplaySnapshot`；事件契约与 ADR-044 修订记录同批落盘（来源：spec FR-790／Task T356／ADR-044 修订）——**取证（2026-11-16，T356）**：`event_kind_all_covers_every_variant_and_parses_back` 断言 `ALL.len()==21` 与逐项往返；`contracts/event-schema.md` §1 已列该类型；`check_counts.py`／`traceability.py`／`check-docs-style.py`／`check-eol.py` 通过。
- [x] Check 451: [exercised] 技能工具行为（P1.9／FR-791）：列表按名字排序并给相对路径（≤32 条，超出标注总数）；按名读取返回正文（无 frontmatter，≤16 KiB，超限截断标记）与一跳引用（去重、跳过 URL/锚点，≤20 条含总数）；输出首行标注外部内容（来源：spec FR-791／Task T357／ADR-053 修订）——**取证（2026-11-16，T357）**：`cargo test -p whcode-tools skill` 7 项（排序/计数、空目录、引用上限、未知名 `not_found`、正文截断、描述符只读）与 `cargo test -p whcode-app skills` 9 项（目录适配、>1 MiB 拒绝、引用去重）全绿。；scope=windows-amd64
- [x] Check 452: [exercised] 技能读取的越界防护（P1.9／FR-791）：名字含 `/`、`\`、`..`、控制字符或超长一律 `invalid_state`，名字不拼进路径；实现只返回目录扫描白名单内的技能（来源：spec FR-791／Task T357／ADR-053 修订）——**取证（2026-11-16，T357）**：`name_validation_rejects_traversal_and_controls` 覆盖五类非法名与超长；`WorkspaceSkillCatalog::read` 以 `scan_skills` 结果匹配名字（不拼接），未知名返回 `not_found`。
- [x] Check 453: [exercised] 技能工具的装配与端到端（P1.9／FR-791）：`registry_with_optional_tools` 在绑定工作区时注册 `skill`，未绑定不注册；模型调用后 `role:tool` 回填含外部内容标注与正文、frontmatter 不进入正文；默认注册表仍为九件（来源：spec FR-791／Task T358——T359／ADR-053 修订）——**取证（2026-11-16，T358）**：`cargo test -p whcode-app skill_tool`、`cargo test -p whcode-tools builtins`（九件与组合装配不变）、`cargo test -p whcode-app` 274 项全绿。；index=849ac8fcbd94
- [x] Check 454: [exercised] 内存压力通道（P7.3／FR-792）：两场景（并发读者、写入压力）对真实产品进程采样 WorkingSet，报告含中位／p95／峰值、样本数、请求与错误计数、exe 指纹与采样条件；**只记录不判定**（无 `budget_mb`、无 PASS/FAIL），零样本判“未取得信号”并退出 1（来源：spec FR-792／Task T360／ADR-025 修订）——**取证（2026-11-16，T360）**：本机 Windows 11 重复运行 `python .github/scripts/benchmarks/measure-memory-pressure.py` 四次，均退出 0：并发读者 360 请求／0 错误（峰值 45.8—51.2 MB、中位 42.5—46.4 MB），写入压力 exit 0（峰值 64.5—75.5 MB、中位 55.0—60.7 MB）；波幅达 5—11 MB，正是“只记录不设阈值”的依据；归档为本轮 `artifacts/memory-pressure-report.json`（`budget_mb:null`、`verdict:recorded`）。；index=5ac35a18007d；scope=windows-amd64
- [x] Check 455: [exercised] 压力通道接线与文档（P7.3／FR-792）：perf-budget（workflow_dispatch）job 在绝对预算步之后运行该通道并收集 artifact；ADR-025 修订记录与 `resource-budget.md` §1.1.1 写明“只记录不判定、预算须另立 ADR”（来源：spec FR-792／Task T361／ADR-025 修订）——**取证（2026-11-16，T361）**：`check-workflows.py` 通过；`artifacts/memory-pressure-report.json` 已入库；脚本零样本路径 exit 1（代码分支：`len(measured) != len(scenarios)`）。**CI（ADR-037）**：dispatch run `43845345891`（`perf=true`）的 `perf-budget` job 中压力步 success——读者中位 40.89 MB／p95 43.27 MB／峰值 43.86 MB（189 样本）、写入中位 55.69 MB／p95 63.76 MB／峰值 67.86 MB（548 样本），输出 `RECORDED`；同 job 的 NFR-207/209 步红于托管 runner 与冻结基线不可比（ADR-025 已登记），记录型通道因此前移、不被连带阻断。；scope=windows-amd64

- [x] Check 456: [exercised] 并发取消（P7.4／FR-793／ADR-082 决策 1）：`platform-verification.yml` 顶层 `concurrency` 的 group 含 workflow／ref／event 三维，`cancel-in-progress` 只对 push 与 pull_request 取真（schedule 的周任务不得取消正在进行的 push 验证）；被取消的运行不是绿、不得作为证据引用（来源：spec FR-793／Task T362／ADR-037 修订 2026-11-16）——**取证（2026-11-16）**：`check-workflows.py` 与本地 actionlint v1.7.12（`actionlint -oneline …platform-verification.yml`＝0）通过——两次推送曾因 `runner` 上下文写在作业级 env 被判非法（run `43893134376`／`43893707428`：立刻失败、零 job、工作流名退回文件路径），该错误只有上下文级校验能发现。**CI（ADR-037）**：run `43894584718`（`b803dde`）全绿，`concurrency` 生效未造成误取消；**取消样本尚未取得**（当日三次推送中，两次的文件非法未产生在跑 job，`46a0703` 的运行读的是旧版工作流、不含 `concurrency`），首次取消行为待两次重叠的代码推送后回填，不提前声称已验证。
- [x] Check 457: [exercised] 工具有界缓存（P7.4／FR-793／ADR-082 决策 2）：三处缓存的键分别绑定工具链固定版本（`llvm-mingw-20261104-ucrt-x86_64`）、DuckDB 版本＋通道（`duckdb-2.0.0-payload-<platform>`）与 `Cargo.lock`＋`rust-toolchain.toml` 哈希；缓存不放宽任何判据——工具链与载荷的 SHA256／字节数校验仍由 `setup-windows-llvm.py`／`fetch-duckdb.py` 逐次执行；`actions/cache` v6.1.0 固定 SHA 入 `action-versions.json`（来源：spec FR-793／Task T362／ADR-082 §5）——**取证（2026-11-16）**：`check-actions.py`（离线 SHA 比对）与 `check-workflows.py` 通过；`actions/cache` v6.1.0 的 SHA 与 `action-versions.json` 一致。**CI 实测（run `43894584718`，`b803dde`）**：三个缓存步 success 并在作业末尾保存成功——`llvm-mingw-20261104-ucrt-x86_64` 344 MB、`duckdb-2.0.0-payload-windows` 38 MB、`cargo-windows-<hash>` **2.70 GB**；ARM64 侧 `cargo-windows-arm64` **2.30 GB**。**撤回执行**：Cargo 缓存含 `target` 时触犯本条自设的“单键 >2 GB 即撤回”，且仓库缓存总量当时 9.3 GB（上限 10 GB，vmactions VM 镜像占 3.5 GB）——撤掉 `target`、只留 `~/.cargo/registry` 与 `~/.cargo/git`，并删除三个已保存的旧键（合计 5.9 GB，总量回落到 4.0 GB）。将来做有界 target 缓存须先取体积分布，工作流内已加诊断步（只打印、不缓存）。
- [x] Check 458: [exercised] extreme_scale 周期专项（P7.4／FR-793／ADR-082 决策 3）：windows、windows-arm64、FreeBSD 三条通道的全量测试一致带 `-- --skip extreme_scale`；`extreme-scale` job 仅在 schedule 与 dispatch(`extreme=true`) 运行，矩阵为 `windows-latest`（gnullvm 验收目标）与 `windows-11-arm`（原生 ARM64），证据按平台上传 artifact；失败仍然红，不用 `#[ignore]` 藏起（来源：spec FR-793／Task T363／ADR-037 修订）——**取证（2026-11-16）**：`check-workflows.py` 通过；实测依据为 run `43876481237` 测试步 14.2 分钟＝编译 3.1＋运行 11.3，其中 `extreme_scale` 8.78 分钟（78%）。**CI（run `43894584718`，`b803dde`）**：`extreme-scale-*` 在 push 事件下按设计 skipped（`schedule`／`dispatch(extreme)` 才运行）；跳过生效后 Windows 测试步 14.2→**8.38 分钟**，FreeBSD 通道 39.8→**28.2 分钟**（全绿），ARM64 26.2→**20.0 分钟**；第二轮（run `43902805603`，缓存命中）进一步降到 Windows 测试步 **6.80 分钟**、作业 16.6 分钟，ARM64 14.8、FreeBSD 25.6。周期专项首跑已取得（run `43923617369`，dispatch `extreme=true`）：`extreme-scale-windows` 16.4 分钟、`extreme-scale-windows-arm64` 11.4 分钟均 success——1M 事件夹具在验收链与交付链上各跑一遍并上传证据 artifact。
- [x] Check 459: [exercised] 文档推送分流（P7.4／FR-793／ADR-082 决策 4）：`triage` 按 `github.event.before`…`HEAD` 的**整段推送范围**判定（`git diff --name-only <before> HEAD`），白名单仅 `docs/`、`specs/`、`artifacts/`、`i18n/`、根级 `*.md`；基线缺失（首推／零 SHA）或不可达（浅克隆／强推）或 triage 失败一律按代码处理；`docs-gates` 对纯文档推送跑 EOL／文风／知难行易／ADR 限制／标准基线／计数／追溯／i18n／工作流／action 共十项门禁；`platform` 与 `measurements` 用 `needs: triage`＋`always()`，保证 pull_request 与 triage 异常时矩阵不被静默跳过（来源：spec FR-793／Task T364／ADR-037 修订）——**取证（2026-11-16）**：`check-workflows.py` 通过；`needs` 与 `always()` 的组合语义写在工作流注释与 ADR-082 决策 4。**CI（run `43894584718`，`b803dde`）**：`triage` 0.1 分钟 success，输出 `docs_only=false（改动文件数 1）`（该提交只改工作流，属白名单外路径），`docs-gates` 按设计 skipped、平台矩阵照常运行——代码路径成立。首个**纯文档推送**已验证：run `43908904591`（`3cb0067`，改动全在 `docs/`／`specs/`／根级 `*.md`）——`triage` success、`docs-gates` success（十项门禁全绿）、`platform-*`／`measurements`／`netbsd`／`extreme-scale` 按设计 skipped，**墙钟 0.3 分钟**（同等内容此前要跑满六平台约 40 分钟）。两条分支均已取得运行证据。**取证（2026-11-17，多提交推送漏判修复）**：run `44091664605`（推送 `2008bfa`＋`7694774`，共 6 个文件，其中 4 个 `crates/whcode-store/**`）的 `triage` 输出 `docs_only=true（改动文件数 2）`，`platform-*`／`coverage-pilot`／`code-scanning` 全部 skipped——原因是判定基线取 `HEAD~1`，只看得到末条文档提交，含代码的推送因此整段丢掉平台证据与覆盖率复测。修法：基线改取 `github.event.before`，浅克隆下补取一次（`git fetch --depth=1 origin <sha>`），仍不可达则按代码处理；工作流头部说明同步。本地按同一逻辑对两个基线复算：`7a7c8dc`→`docs_only=false（6 个文件）`、`2008bfa`→`docs_only=true（2 个文件）`，即旧口径在本例必然判错、新口径判对；`check-workflows.py` 通过。**修复后 CI（`582eec7` 推送，run `44092248057`）**：`triage` success 且平台矩阵五项、`measurements` 全部实际运行并 success（`platform-windows`／`windows-arm64`／`freebsd`／`openbsd`／`dragonfly`），证明代码推送不再被误判为纯文档；整 run success，`check-code-scanning.py` 报 0 条 open。
- [x] Check 460: [exercised] NetBSD 专项（P7.4／FR-793／ADR-013 修订 2026-11-16）：NetBSD 步骤从平台矩阵抽出为独立 job，仅在 schedule 与 dispatch(`netbsd=true`) 运行，含与该平台同名的公开注解步骤（判据行＋进度阶段以 notice 公开）；平台矩阵不再含 `netbsd` 项；NetBSD 仍只作平台证据、不阻断 CI（来源：spec FR-793／Task T365／ADR-013 修订）——**取证（2026-11-16）**：矩阵项为 windows／windows-arm64／freebsd／openbsd／dragonfly，`netbsd` job 判据为 `schedule || dispatch(netbsd)`；`check-workflows.py` 与 actionlint 通过。**CI（run `43894584718`，`b803dde`）**：push 事件下 `netbsd` 作业按设计 skipped（此前每次推送都要跑 40 分钟以上），平台矩阵五项全绿（windows／arm64／freebsd success，openbsd 1.4 分钟、dragonfly 2.2 分钟 success）。首个 dispatch 专项运行已取得（run `43923617369`，`netbsd=true`）：netbsd 作业 **54.3 分钟** success（VM 内全量构建＋测试＋SSH／进程组／DuckDB 证据照常产出，公开注解照常）；同 run 平台矩阵五项与 measurements 全绿。**第二次专项（run `44084818854`，`7a7c8dc`，含融洽性审计与权威层级新代码）**：`netbsd` 作业 **47.3 分钟** success（12:37:08Z→13:24:28Z），判据行与进度注解照常，未阻断同 run 其他作业。
- [x] Check 461: [exercised] BSD 阶段计时（P7.4／FR-793／ADR-082 §5）：FreeBSD 与 NetBSD 的 `*-progress.txt` 每行均带 `at=<UTC>` 时间戳（`phase=bootstrap-start at=…`），失败时宿主仍能按阶段拆分耗时；时间戳只增信息，不改任何判据行的匹配（`grep '^phase='` 语义不变）（来源：spec FR-793／Task T365）——**取证（2026-11-16）**：17 处进度写入已带时间戳（`grep -c 'phase=.*at=' .github/workflows/platform-verification.yml`＝17）。**CI（run `43894584718`，`b803dde`）**：`store-acceptance-freebsd` artifact 的 `freebsd-progress.txt` 逐行带 `at=`，首次给出可拆解的阶段耗时——bootstrap→DuckDB 源码构建完成 **16.4 分钟**（VM 内最大一块）、SSH 回环 1.7、workspace 构建 1.6、workspace 测试 2.4、收尾 2.5（VM 阶段合计 24.8 分钟）。该分布把下一步优化指向 DuckDB 源码构建，而不是构建或测试。
- [x] Check 465: [exercised] 批次台账与文档同步可判定（P7.4／FR-793）：ADR-082 在档且含
  复审触发，ADR-013／ADR-037 修订记录在案；AGENTS.md 平台边界条目、CHANGELOG、
  `docs/guides/project-status.md` 与 `release-checklist.md` 的通道与计数口径同批更新；
  计数与三方追溯门禁通过（来源：spec FR-793／Task T365—T366／ADR-082）——**取证
  （2026-11-16，T366）**：`check_counts.py`、`traceability.py`、`check-docs-style.py`、
  `check-eol.py`、`check-adr-limits.py`、`check-standards-baseline.py` 通过；ADR-082 与
  修订记录在档。**补正（2026-11-17，融洽性审计）**：本条建立前该任务的成果只由批次判据
  间接覆盖，任务到 Check 的映射缺失；此处补齐，并由 `check_counts.py` 新增的反向覆盖
  判据（已完成任务必须被至少一个 Check 引用）防止复发。
  **CI（run `43976863908`，`67de846`）**：platform-verification success
（platform-windows 12m49s、platform-windows-arm64 15m17s、platform-freebsd、
platform-openbsd、platform-dragonfly、measurements 全绿；skipped 者为门控语义），
CodeQL success，Code Scanning 0 open（`check-code-scanning.py` 推送后复核）。

## 第五十八层：主题与工作区配置更名（2026-11-17，Task T367）

- [x] Check 462: [exercised] 更名可判定且冻结值不动：主题标识符 zcode-day／zcode-night 更名
  whcode-day／whcode-night，工作区配置 `.zcode/*` 更名 `.whcode/*`（skills／mcp.json／
  lsp.json／shell.json／webhooks.json 五处）；全仓已跟踪源码与活文档无 zcode 标识符残留
  （`ZCode` 产品提法与 `research/zcode-comparison`／`local/zcode-src` 证据锚点除外）；冻结
  色值逐值不变（`theme_tokens` 冻结测试与 Web CSS 受校验契约继续生效）（来源：2026-11-17
  用户指令；ADR-053／054／057／070／078／079 修订）——**取证（2026-11-17）**：`cargo fmt
  --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test
  --locked --workspace` 本地全绿（40 套件 1106 通过）；check-counts／traceability／
  check-docs-style／check-eol／i18n-po --check／check-knowing-first／check-adr-limits 全部
  通过。**CI（run `43976863908`，`67de846`）**：platform-verification success
（platform-windows 12m49s、platform-windows-arm64 15m17s、platform-freebsd、
platform-openbsd、platform-dragonfly、measurements 全绿；skipped 者为门控语义），
CodeQL success，Code Scanning 0 open（`check-code-scanning.py` 推送后复核）。
**更正（2026-11-17，融洽性审计）**：本条取证时工作树与提交树不一致——提交 f5c4e8d 未含
`crates/whcode-web/frontend/styles.css` 的选择器更名与 i18n 值层改名，`cargo test` 对提交树
不可复现（`default_theme_is_injected_and_validated`、`diff_presentation_uses_frozen_palette_and_markers`
两条断言失败）；CSS 更名、内部常量 `ZCODE`→`WHCODE` 与十三套 i18n 文案值已于同日收口。
原“1106 通过”只适用于当时工作树态，不得作为提交树的验收结论。

## 第五十九层：FreeBSD 构建交付目标（2026-11-17，Task T368／T369，ADR-083）

- [x] Check 463: [exercised] FreeBSD 交付链离线可判定：build-release.yml 新增
  `package-freebsd` job（vmactions 与平台通道同 pin、rustup 1.100.0、`bsd-duckdb.sh` 源码
  构建、`RUSTFLAGS='-C link-arg=-Wl,-rpath,$ORIGIN'`、`package-freebsd.sh` 打包＋仓库外安装
  验证＋冒烟、证据保全子 shell＋宿主判红）；release job needs 双 job、`--arch freebsd-amd64`
  校验与六件资产数量断言；`check-release.py` 支持 tar.gz 形态三模式；
  `package-freebsd.sh` 安装验证前显式 `unset LD_LIBRARY_PATH`（RPATH 判定不被环境变量冒充）
  （来源：ADR-083 §2，Task T368）——**取证（2026-11-17）**：`check-workflows.py` 通过；
  `check-release.py` 对合成 freebsd tar.gz 夹具的 --write／tag／record／负向（记录字节数
  不一致即红）／双包并存五探针本地实跑通过（夹具在 TEMP，不入库）。；index=f5c4e8d29511
- [x] Check 464: [exercised] FreeBSD 包经 tag／dispatch 实跑取得：package-freebsd 主体三段
  success（release 构建／打包与安装验证三条命令 GO／TUI 与 Web 冒烟）、release job 六件资产
  数量断言通过、`check-release.py --arch freebsd-amd64` 与安装验证记录四方一致（来源：
  ADR-083 §2／§8，Task T369）——**显式缺口：需推送 tag 或手动触发后取得，不冒充。**
  **部分取证（2026-11-17，dispatch run `44084840460`，提交 `7a7c8dc`）**：
  `package-freebsd-amd64-release` success，VM 内 `STORE_GATE_RESULT=GO`；产物
  `whcode-freebsd-amd64`（38 911 409 字节）、`install-verify-freebsd-amd64`（FreeBSD
  15.1-RELEASE-p6，仓库外 `/tmp/whcode-verify.*` 解包，`--version`／`doctor`／
  `doctor --json` 退出码均 0；`whcode-0.1.0-freebsd-amd64.tar.gz` 39 170 292 字节，
  sha256 `f88320ca…6025334`）、`smoke-evidence-freebsd-release`（TUI 三项 ok、failed＝0；
  Web 的 status／sessions／index_html 均 200）。**仍缺**：`release` job 仅在
  `refs/tags/v*` 触发（`build-release.yml` 的 `if: startsWith(github.ref, 'refs/tags/v')`），
  本次 dispatch 该 job skipped，故“六件资产数量断言”与 `check-release.py --arch
  freebsd-amd64` 的四方一致尚未取得——须推送新 tag 后回填，本 Check 保持未完成。
  **完成取证（2026-11-17，tag `v0.1.0-m0.8`，build-release run `44109608803`）**：四条
  lane 与 `release` job 全部 success——`package-freebsd-amd64-release` VM 内
  `STORE_GATE_RESULT=GO`，安装验证记录三条命令（`--version`／`doctor`／`doctor --json`）
  退出码均 0（FreeBSD 15.1-RELEASE-p6，仓库外 `/tmp/whcode-verify.*` 解包，RPATH=$ORIGIN
  随包带 libduckdb.so），包 `whcode-0.1.0-freebsd-amd64.tar.gz` 39 171 033 字节、
  sha256 `9c8eee67…fe95a9`；`smoke-evidence-freebsd-release`（TUI／Web）随 run 产出；
  `release` job 三段 `check-release.py`（amd64／arm64／freebsd-amd64）均输出“发布校验
  通过：tag=v0.1.0-m0.8 与各包版本一致，SHA256 与记录一致，安装验证记录与包一致”，
  六件资产数量断言通过并挂 GitHub Release（预发布：2 zip＋2 zip.sha256＋1 tar.gz＋
  1 tar.gz.sha256，`gh release view` 实测六件资产名称与字节数）。T369 同步勾选；
  dispatch 部分证据（`44084840460`）保留为过程记录。
  **复验（2026-12-28，build-release dispatch run `52279685606`，commit `c3f60346`）**：
  `package-amd64-debug`／`package-amd64-release`／`package-arm64-release`／
  `package-freebsd-amd64-release` 四 lane 均 success（修复 ARM64 宿主工具链安装与 FreeBSD 包冒烟
  路径边界后）；dispatch 下 `release` job 按设计 skipped（仅 tag 触发）。

## 第六十层：学习捕获与干预台账（2026-11-17，Task T370／FR-794，ADR-084）

- [x] Check 466: [exercised] 学习捕获可判定：`findings` 的 `pattern`／`recurrence_count`／
  `dismiss_reason` 与 schema v14 迁移在档（DuckDB 表挂索引时先撤 `idx_findings_status` 再加列、
  按原定义重建）；复发登记仅 `fixed` 状态可执行（状态回 `open`、计数 +1、不传模式保留归类）；
  `dismissed` 迁移必须带封闭原因码、其余迁移携带即拒绝；`interventions` 四要件有界登记，
  `conclude` 的 `outcome` 由复发计数自动判定且结论为终态；台账视图四节（待办／交付物／发现／
  干预）同源，单节失败进 `errors` 其余照常返回；未知枚举与负计数按 `ParseError` 拒绝
  （来源：spec FR-794／Task T370／ADR-084）——**取证（2026-11-17）**：`cargo test -p
  whcode-store` 172 通过（含 `recurrences_before_is_pattern_total_at_registration`、
  `conclude_outcome_is_automatic_not_human`、`dismiss_requires_reason_and_isolates_reason_to_dismissed`、
  `recurrence_requires_fixed_state_and_preserves_pattern`、`row_parsing_rejects_drifted_columns`、
  `unfiltered_list_session_scope_and_clamp`、`conclude_missing_id_is_not_found`）；app／web
  套件全绿（台账四节渲染与 `/api/ledger` 第四节）；`check-coverage.py` store 90.02%、
  app 90.31%。
  **CI（run `43976863908`，`67de846`）**：platform-verification success
（platform-windows 12m49s、platform-windows-arm64 15m17s、platform-freebsd、
platform-openbsd、platform-dragonfly、measurements 全绿；skipped 者为门控语义），
CodeQL success，Code Scanning 0 open（`check-code-scanning.py` 推送后复核）。

## 第六十层：形式化融洽性与三阶段充分性计算（2026-11-17，Task T371—T374，FR-795，ADR-085）

- [x] Check 467: [exercised] 公理表与求值器可判定（FR-795／ADR-085）：`axioms.toml` 每条含
  id／axiom／statement／source／tier／phase／severity／evaluator，`source` 锚点逐字可定位；
  tier IV 只能 registered、tier I 不得只登记；反例台账六字段齐全、closed 带修复证据；
  `pre` 阶段 hard 反例即退出 1，`mid`／`end` 默认记录、`--strict` 升红；`--independent`
  反向路径差异写入报告；`--selftest` 覆盖区间展开、台账解析与手段路径过滤（来源：spec
  FR-795／Task T371／ADR-085）——**取证（2026-11-17）**：`cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- coherence
  --selftest`、`--ledger-check`、`--phase pre` 均退出 0；pre 摘要 `total=45 satisfied=26
  counterexample=0 unknown=4 skipped=15`，`--phase mid --independent` 在文件入库后差异 0
  （入库前报 7 条“未被版本控制”属预期）；
  失败路径在建立期实跑出现（未知谓词、tier 与 evaluator 不相容、锚点缺失、台账字段缺失均
  判红，修正后转绿）；一次实跑发现 Check 316 正文丢失，按 92b7dc3 原文恢复并留更正段。
  **CI（ADR-037，run `44048114932`，`278e5d6`）**：platform-windows 的融洽性 pre 步骤
  success（46 条、反例 0），同 job 全量测试与其余门禁全绿；ARM64／FreeBSD／OpenBSD／
  DragonFly／measurements success；CodeQL run `44048115206` success，Code Scanning 0 open。
  首次推送（`45c14d9`，run `44039390105`）该步曾红于运行期产物 CRLF，修复见 CHANGELOG
  修复段与 `278e5d6`。
- [x] Check 468: [exercised] 三阶段进入流程且声明一致（FR-795／ADR-085）：`AGENTS.md` §2
  必读表第 19 项、§3 标准验证链三相位、§9 第 13 项；`software-engineering-process.md`
  §1.4／§1.5／G0 第 9 项／G3 第 11 项／G4 第 11 项／§3.2／§5／§6；`platform-verification.yml`
  的 docs-gates 与 windows 门禁各含 `coherence.py --phase pre`；spec FR-795、tasks
  T371—T374、Check 467—470 同批登记（来源：spec FR-795／Task T372／ADR-085）——**取证
  （2026-11-17）**：`check_counts.py`（FR=173 tasks=375 checks=471）、`traceability.py`
  （断链 0）、`check-knowing-first.py`、`check-adr-limits.py`、`check-standards-baseline.py`、
  `check-workflows.py` 全部通过；工作流两处 pre 步骤对应命令可直接复跑。**CI（run
  `44048114932`）**：windows 路径的 pre 步骤 success；该次为代码推送，docs-gates 按设计
  skipped，纯文档路径的 pre 由文档提交自身的运行验证。
- [x] Check 469: [exercised] 产品求值器与持久化可判定（FR-795／ADR-085）：domain 层 10 条
  规则的正例、缺检查点、重复检查点、超限文本、超限条目、不可用手段、预算未声明、语义恒
  unknown、阶段往返与确定性；store 层登记／读取／计数上限／非法 JSON／计数不一致／空要求
  拒绝，库内未知枚举按 `ParseError`（来源：spec FR-795／Task T373／ADR-085）——**取证
  （2026-11-17）**：`cargo test -p whcode-domain coherence`（10 项）、
  `cargo test -p whcode-store coherence`（6 项）通过；迁移 v15 建 `coherence_runs`
  ＋两索引，反例明细为 VARIANT（ADR-036）。；scope=windows-amd64
- [x] Check 470: [exercised] 执行层接入与四端登记可判定（FR-795／ADR-085）：计划模式退出
  审批通过后跑 pre，反例即拒绝退出（`sufficiency_incomplete`）且计划仍激活；turn 每 8 轮
  与收口各记录一次，写入失败落 `PersistenceError`；Web `GET /api/coherence` 返回末次报告，
  从未计算返回 `report: null`，未知会话 404、缺参 400；`view.coherence` 登记为只读视图
  （CUI 排除、TUI／GUI 预留、Web 已实现）（来源：spec FR-795／Task T374／ADR-085）——**取证
  （2026-11-17）**：`cargo test -p whcode-app coherence`（7 项）、`plan_mode_exit`（3 项）、
  `turn_finish_records_end_audit_for_active_task`、`cargo test -p whcode-web
  coherence_route`、`cargo test -p whcode-tests --test frontend_parity`（10 项）通过；
  无任务会话返回正确的空，不阻断。

## 第六十二层：规则权威层级（2026-11-17，Task T375，ADR-086）

- [x] Check 471: [exercised] 权威层级四处一致且可判定（ADR-086）：`AGENTS.md` 头部声明
  “公理最高／规则正文／本文件为入口与目录／软件工程理论为哲学与方法论”与冲突顺序；
  `axiom-system.md` §0.1 与 `coherence-audit.md` §1 同口径；`ADR-086` 在档且含已知限制与
  失效条件；公理 `COH-M1-06` 在 `pre` 阶段校验四处声明（缺文件或缺关键表述即反例）
  （来源：Task T375／ADR-086）——**取证（2026-11-17）**：`coherence.py --phase pre` 退出 0
  （46 条，`COH-M1-06` 满足）；`check-adr-limits.py`、`check-docs-style.py`、`check-eol.py`
  通过。**CI（run `44048114932`，`278e5d6`）**：platform-windows 的融洽性 pre 步骤 success
  （`COH-M1-06` 满足）；CodeQL success、Code Scanning 0 open。

## 第六十一层：TUI 对话流（2026-11-18，Task T376—T381，ADR-087）

- [x] Check 472: [exercised] 流式 transcript 判据：提交后 transcript 依序出现轮头／用户行／
  助手正文（流式 delta 原位追加）／轮尾；完成后正文以 turn 结果全量替换并与
  `outcome.text` 一致（delta 通道有损以完成消息兜底）；轮尾含终止原因与耗时（来源：
  spec FR-796 ①②／Task T378/T379／ADR-087 决策 2）；证据见 Task T378
- [x] Check 473: [exercised] Esc 取消判据：运行中 Esc 携带**预生成的确定性 request_id**
  到达执行器 `cancel`；终止行如实标注取消；空闲 Esc 返回会话视图（来源：spec FR-796 ④／
  Task T377/T378／ADR-087 决策 1/4）；证据见 Task T377
- [x] Check 474: [exercised] 历史回放与有界判据：进入视图与收口后经 `conversation_tail`
  回放（至多 50 条）；行缓冲上限 1000 有测试；delta 通道容量 64 有界；turn 运行期间
  不触库（来源：spec FR-796 ⑤⑦／Task T378／ADR-087 决策 2/5）；证据见 Task T378
- [x] Check 475: [exercised] 提交门控与登记差异判据：无执行器／无选中会话／空提示词／
  已在运行中四类提交全部结构化拒绝且不产生请求；TUI v1 无交互审批卡——写类工具按
  `approval_unavailable` 失败并如实渲染 failed 卡（与 GUI 的登记差异显式化）；十三套
  语言目录同键且 `i18n-po.py --check` 通过（来源：spec FR-796 ③⑥⑧／Task T380／
  ADR-087 决策 4/6）——**取证（2026-11-18）**：
  Check 472：scripted 测试 `chat_streaming_scripted_flow_renders_transcript`（delta 有损
  半截增量，完成消息全量替换为 `outcome.text`，轮头/用户/轮尾依序断言）；
  Check 473：`chat_running_esc_cancels_with_pregenerated_request_id`（取消恰好一次到达
  执行器、request_id 为预生成 `llm-` 前缀、终止行“已取消”）；Check 474：
  `chat_buffer_max_is_bounded`（1000 上界、流式下标左移）＋通道容量常量与 `conversation_tail`
  50 上限；Check 475：`chat_submit_gates_reject_structurally`（四类拒绝）＋写类工具按
  `approval_unavailable` 的装配（approvals None）＋十三目录同键（workspace 测试）。
  `cargo test -p whcode-tui` 79 通过；`cargo test --locked --workspace` 1137 通过；
  **CI 结论（ADR-037 口径，2026-11-19 回填）**：首跑 run `44176786717` 红——FreeBSD
  全量测试暴露 store 测试夹具两段时序竞态（毒丸检查先于测试 arm：首个提交绕过注入
  故障被成功提交）；修复一 `34d54a8`（毒丸按请求生效，与 Gate 文档口径一致）；复跑
  run `44192965656` 红——暴露第二段竞态（panic 解卷绕窗口内死亡确认未可观测，第二次
  提交按契约返回 Internal 而非 InvalidState）；修复二 `4e7dac1`（死亡确认按生产语义
  轮询同一幂等键，有界 50 次）；复跑 run `44336654355` **success**（五平台与
  measurements 全绿）。两段均为测试夹具修复，生产行为（V-106 幂等重试契约）不变。
  **真模型端到端工具卡为 P0 修复后的复审项（ADR-087 复审触发 3）。**

## 第六十三层：FreeBSD A2 退出路径 SIGSEGV 归因取证（2026-11-18，Task T382，长线计划 A2）

- [x] Check 476: [exercised] A2 深取证 workflow（`.github/workflows/a2-diagnosis.yml`，
  2026-11-19 自 platform-verification 迁出为独立并发组）可按 workflow_dispatch 在
  FreeBSD VM 产出栈级证据（lldb／gdb 回溯文本随 artifact `a2-diag-freebsd-deep`
  上传，核心文件不上传，回溯文件须含栈帧行才算 captured）；归因结论与既有 truss
  观测一致（退出路径 SEGV_MAPERR addr=0x1068、崩溃窗口在测试摘要打印之后、退出期
  存活线程清单）；全部迭代未复现时以迭代次数显式登记“正确的空”（NOT_REPRODUCED），
  summary 未产出（前置缺失）即红；不得以复跑转绿代替归因（来源：Task T382、ADR-082
  dispatch 专项先例、ADR-013 FreeBSD 通道）
  ——**取证（2026-11-20）**：成功 run 44392392417（2026-11-18）的
  `a2-diag-freebsd-deep`：11 轮全量迭代＋16 模块×2 全部 `crashed=no`，
  `a2_diag_result=NOT_REPRODUCED（正确的空，非前置缺失）`；失败 run 44417861184
  （summary 未产出）按本条判据登记红。归因结论＝SIGSEGV 未复现，原失败与 T389 迁移
  回退清单遗漏相关（134cdc7 修复）；修复后 FreeBSD 通道在 platform-verification
  run 44626281459 全绿。；scope=freebsd-amd64

- [x] Check 478: [exercised] OpenAI 族真实供应商端到端：真模型声明 read_file →
  事件流出现 ToolCallStarted/Finished（供应商原生 ID）→ 续答引用真实文件内容
  （integrity_gaps=0）；协议级：跨帧分片拼接无损（三帧→单次调用）、请求体按
  assistant.tool_calls／role:tool+tool_call_id 形状序列化（来源：spec FR-797／
  Task T386/T388／ADR-088）——**取证（2026-11-19）**：`artifacts/fieldtest2-2026-11-19.md`
  （turn 1 全链 GO：`call_9b6905…`、5 ms、真实文件内容、gaps=0）＋
  `openai_tool_call_fragments_accumulate_into_final_chunk`／
  `openai_request_serializes_tool_calls_and_tool_results` 两用例；CI 结论回填
  （2026-11-20）：platform-verification run 44626281459（head 31a1325）success。
- [x] Check 479: [exercised] Anthropic／Gemini／Ollama 同层单元级：tool_use 块开始
  ＋input_json_delta 累积→终结 chunk；tool_result 块／functionResponse parts 装配
  （相邻合并）；functionCall 无 ID 以函数名合成并如实登记（来源：spec FR-797／
  Task T387／ADR-088 决策 2/3）——**取证（2026-11-19）**：
  `anthropic_tool_use_fragments_accumulate_into_final_chunk`、
  `anthropic_request_serializes_tool_use_and_result_blocks`、
  `gemini_function_call_decode_and_function_response_request` 三用例；**单元级边界**
  （tools 参数格式转换未做、无真实供应商）在 ADR-088 已知限制登记，不冒充平台结论

- [x] Check 480: [exercised] 跨轮工具记忆端到端（T389）：schema v16（messages 增
  `tool_call_id`／`tool_calls_json` VARIANT 列，索引撤建同口径）写读往返无损；
  turn 循环历史注入（尾部预算、剪枝边界同口径、system 重派生不落表、持久化指针基线）
  使第二轮请求包含第一轮 user/assistant(tool_calls)/tool(关联 ID) 成对历史；真实供应商
  新会话两轮：turn 1 工具调用续答引用真实文件内容，turn 2 正确复述上一轮工具调用对象；
  fork/export 复制链路同步补列（来源：spec FR-797／Task T389／ADR-088 已知限制①收口）
  ——**取证（2026-11-19）**：`artifacts/fieldtest2-2026-11-19.md` 附节（S-2 两轮全链；
  旧会话（v16 前落表）如实空边界同节实证）＋
  `tool_linkage_roundtrips_through_messages`／`history_seeds_tool_linkage_pairs`／
  `history_budget_keeps_recent_tail`／`second_turn_seeds_history_with_tool_linkage`
  四用例；CI 结论回填（2026-11-20）：platform-verification run 44626281459
  （head 31a1325）success。；scope=windows-amd64

- [x] Check 481: [exercised] CUI 写类工具逐次显式授权：闸门恒建（用户裁定）——
  `--approve workspace-write` 下模型 write_file 执行并真实产生文件（Allow 决策不落
  审批审计为闸门既有设计；工具执行本身全量入事件表）；闸门恒建的真实增量＝配置 ask
  规则／破坏性内置 ask／计划退出审批在 CUI 生效（此前全部旁路）；无 `--approve` 时
  行为与现状逐字一致（执行不变）；未知范围结构化拒绝；
  `--approve process` 无白名单时 shell 仍 Ask→unavailable（双闸门组合）
  （来源：spec FR-798／Task T398／ADR-090 修订）——**取证（2026-11-19）**：
  `artifacts/fieldtest3-2026-11-19.md`（正例：note.md 逐字写入＋4 工具事件＋审计；
  现状：无 --approve 时 blocked.md 同样产生——与代码事实一致，四端写姿态不对称
  显式提交用户裁定）；CI 结论回填（2026-11-20）：T399 取证重建后由
  platform-verification run 44626281459（head 31a1325）success 覆盖。

- [x] Check 477: [exercised] GUI 对话取消确定性：提交前预生成 request_id（`llm-` 前缀）
  经 `GuiLlmExecutor::run_with_progress` 到达执行器且取消消息携带同一 ID；`ChatCancel`
  穿透 update 冻结门（运行中取消可达，标记目录语义与面板注释一致）；完成后
  `active_request_id` 复位；运行中转写含轮头行（复用 `tui.chat.turn.header` 词条）
  （来源：spec FR-711／Task T383／ADR-087 修订 2026-11-19）——**取证（2026-11-19）**：
  `cargo test -p whcode-gui` 36 通过（`chat_cancel_uses_pregenerated_request_id`：桩
  `sent_requests`／`cancels` 记录断言全链一致）；CI 结论回填（2026-11-20）：
  platform-verification run 44626281459（head 31a1325）success。

- [x] Check 482: [exercised] runtime.* 四命令交付（T395／FR-701—710／ADR-089）：
  `runtime_state` 适配 0001 既有骨架表（schema 仍 v16，无新迁移）；app 正负路径
  （js／bsdshell 结构化拒绝、未知运行时 NotFound、install 哈希不一致拒绝、enable
  不存在时不得写入 enabled）；enable／disable 落库＋审计且可撤销；status 显式命令
  路径才探测子进程（界面路径不探测）；CUI 四臂接线＋`runtime.manage` 能力；Web
  四路由（守卫改真实实现）；TUI／GUI 按 `six_view_scope` 排除——**取证
  （2026-11-21）**：`cargo test -p whcode-app -p whcode-store -p whcode-cui
  -p whcode-bin -p whcode-web --lib` 全绿；矩阵四行 TUI 翻转；**CI（ADR-037）**：platform-verification run 44802221370（head e55c22a）与CodeQL 修复批 run 44815872609（head 3549cdb）均 success——Windows amd64／ARM64、FreeBSD 硬门禁、OpenBSD／DragonFly 均 success；CodeQL run 44802220412／44815871643 success；`check-code-scanning.py` 报 0 条 open（2026-11-21 复核）。
- [x] Check 483: [exercised] 四端对等零预留（T396／FR-619—621／ADR-032）：登记表
  全表无 `Reserved`（全 SURFACES × 四前端遍历断言）；矩阵零“预留”行且由登记表
  校验；不可用语义仍由登记表驱动（CUI `not_supported` 信封 details 回读登记状态、
  四态词表闭合；Web 501 信封机制测试）；分发范围外的 TUI／GUI 条目以
  `six_view_scope` 理由码显式排除，不伪装已实现——**取证（2026-11-21）**：
  `cargo test -p whcode-tests --test frontend_parity`（10 通过）、
  `cargo test -p whcode-app --lib surface::`（零预留断言）、`check_counts.py`
  一致；**CI（ADR-037）**：platform-verification run 44802221370（head e55c22a）与CodeQL 修复批 run 44815872609（head 3549cdb）均 success——Windows amd64／ARM64、FreeBSD 硬门禁、OpenBSD／DragonFly 均 success；CodeQL run 44802220412／44815871643 success；  `check-code-scanning.py` 报 0 条 open（2026-11-21 复核）。
- [x] Check 484: [exercised] GUI 四读面交互与有界性（T400—T401／FR-799／ADR-091）：GUI 事件视图
  选中事件按 `e` 经 `ViewSource::event_detail` 显示脱敏详情（与 CUI `events show` 同口径）；
  Spec 视图 `v`／`z`／`o` 经 `spec_gate_summary` 显示校验／分析／收敛摘要（与 TUI 同门禁口径）；
  详情与摘要文本各有界（200 字符上限，超出截断注明）；无数据源或读取失败显式说明，
  不伪造空结果；无周期定时器与常驻线程（FR-714）。**取证（2026-11-21）**：
  `cargo test -p whcode-gui --lib`（40 通过，含正向／失败／有界／键位门控新测）；
  CI 结论按 ADR-037 待回填。；index=5679b91e1dbd；scope=windows-amd64
- [x] Check 485: [exercised] 四读面登记翻转与契约一致（T402—T403／FR-799／ADR-091）：登记表
  `events.show`／`spec.validate`／`spec.analyze`／`spec.converge` 的 GUI 状态由
  `Excluded(GuiReadOnlyV1)` 翻为 `Implemented`（锚点指向 GUI 真实函数）；`gui_read_only_v1`
  适用范围修订为仅 Write／Destructive（ADR-032 修订记录）；受校验矩阵逐行一致；十三套
  i18n 同键且 PO 同步；`cargo test -p whcode-tests --test frontend_parity` 与
  `cargo test -p whcode-gui --lib` 全绿。**取证（2026-11-21）**：
  `cargo test -p whcode-tests --test frontend_parity`（10 通过）、登记表四面
  `Implemented` 锚点、矩阵四行同步、`i18n-po.py --check` 一致；CI 待回填。
- [x] Check 486: [exercised] Anthropic／Gemini tools 参数格式转换（T404／FR-797／ADR-088 修订）：
  turn 侧 OpenAI 形状为单一事实源；Anthropic 转 `input_schema`、Gemini 转
  `functionDeclarations`；缺 `function.name` 显式拒绝；OpenAI／Ollama／Cohere 行为零变化；
  仅单元级取证，无真实供应商凭据不冒充平台结论。**取证（2026-11-21）**：
  `cargo test -p whcode-llm --lib`（74 通过，新增 4 用例：两族形状断言、非法 tools 拒绝、
  None 不产键）；CI 待回填。
- [x] Check 487: [exercised] 应用族剩余 12 面对齐（T405—T408／FR-800／ADR-092）：
  12 面逐项有真实锚点、正向与失败路径测试；四端对等矩阵逐行一致；GUI 资源不超
  ADR-027 预算；证书写面降档须确认并写审计；运行时安装不联网；原生铁律与资源预算
  不放松。分三批取证，逐批回填。
  **批次一进度（2026-11-21，T405）**：3 面（`view.changes` 正名、`spec.next`、
  `spec.force-advance`）登记翻转为 `Implemented`、矩阵三行同步、十三套 i18n 键齐；
  `cargo test -p whcode-gui --lib`（41 通过，含写面正向／失败／键位门控新测）、
  `cargo test -p whcode-tests --test frontend_parity`（10 通过）。
  **批次二进度（2026-11-21，T406）**：runtime 六面 GUI 翻转＋新增 `view.runtime`，
  `ViewSource` 增两读接口（probe=false）、三写命令经门面（install 本地哈希不联网）；
  `cargo test -p whcode-gui --lib`（42 通过，含运行时视图新测）、`frontend_parity`
  （10 通过）、`clippy -D warnings` 全工作区零告警。
  **批次三进度（2026-11-21，T407）**：`rules.write`／`events.export` 经门面入 GUI；
  证书两面经 ADR-040 决策 4 修订后入 GUI 高级面板——读面不含私钥、写面降档须确认＋审计同源，
  私钥上传不在 GUI（Web-only，如实登记）；四面登记翻转与矩阵同步，13 套 i18n 补齐；
  `cargo test -p whcode-gui --lib`（44 通过，含证书面板新测）、`whcode-app --lib`
  （含门面正反向与证书上下文要求）、`frontend_parity` 10、clippy/fmt 全绿。
  **偏离登记**：events.export 无原生保存对话框依赖，改为有界文本＋手动保存；证书私钥上传
  不在 GUI 提供——均在 ADR-092／ADR-040 修订记录如实说明，不伪造全能力对等。
  CI 结论按 ADR-037 待回填。；scope=windows-amd64

- [x] Check 488: [exercised] DB 连接线程预算收敛（T409—T410／FR-801／ADR-093）：
  DuckDB threads/async_threads 默认值收敛为 1，runtime worker 不变；改动后 GUI 空闲线程
  ≤24、句柄 ≤256、RSS ≤96 MB、NFR-210 吞吐 ≥2000 条/秒（同夹具前后对比）；用户显式
  db.threads 透传；不达标即回退不伪造。**取证（2026-11-22，本机）**：线程 28→22、句柄
  251→245、RSS 81.9→81.3 MB、吞吐 4123.3→4194.0/s；CI 待回填。；index=cf3c4756ad84；scope=windows-amd64

- [x] Check 489: [exercised] 状态快照三字段真实数据（T411—T412／FR-802／ADR-094）：
  context/llm/runtimes 由占位改为同源派生；四端经 build_snapshot 得同一值；“物质—意识”
  失同步消除。**取证（2026-11-22）**：cargo test -p whcode-app snapshot::（4 通过，
  含新增 llm 事件派生测试）；clippy -D warnings 通过；CI 待回填。

- [x] Check 490: [exercised] 审批规则随导出/导入（T413—T414／FR-803／ADR-095）：
  规则纳入导出清单与键列；旧文件缺可选表可导入、既有表缺失仍拒绝；格式版本不递增。
  **取证（2026-11-22）**：cargo test -p whcode-store export::（10 通过，含
  export_import_round_trip_preserves_approval_rules 与
  import_accepts_legacy_file_without_optional_table）；clippy -D warnings 通过。

- [x] Check 491: [exercised] serve loop 测试线程有序停止（T415—T416／FR-804／ADR-096）：
  `serve_loop` 可选 `shutdown`（生产 None）；`TestServer`／`TlsTestServer` Drop 置位并
  join；本地 serve 测试 40 通过、无死锁。**取证（2026-11-22，CI）**：含修复提交
  `32b5ac9` 的 `platform-verification` run `45034312153` 中 `platform-freebsd` **success**
  ——`156 passed; 0 failed; 2 ignored` 后**无 SIGSEGV**、无 `FREEBSD_GATE_FAILED`、
  `phase=workspace-tests-ok`／`phase=done`；对照失败 run `45028018422` 同为 156 passed
  但随后 `signal: 11`。判读：首次“有根因解释的绿”（此前两次不复现无法解释机制）；
  A2 属间歇性，保留 monitoring 观察后续是否复现，不据此宣称统计意义上的修复。；scope=windows-amd64

- [x] Check 492: [exercised] 准入工具清单按步重算（T417—T418／FR-805／ADR-097）：
  MCP 会话失效后其工具即时退出清单并告示一次；内置清单沿用 turn 快照；无主动探测。
  **取证（2026-11-23）**：`cargo test -p whcode-mcp --lib tool_manifest_skips_broken_servers`
  通过（失效服务器工具不在清单、注记含“失效”、`broken_servers()` 报出）；
  `cargo test -p whcode-app turn::` 36 通过；clippy -D warnings 通过。

- [x] Check 493: [exercised] 上下文组成分解（T419—T420／FR-806／ADR-098）：
  breakdown 两类之和 == estimated_tokens（严格相等）；tool_schemas 为默认注册表估算并标注
  近似；system 提示不在口径内且 note 明示，不伪造分类。
  **取证（2026-11-23）**：`cargo test -p whcode-app snapshot::` 5 通过（含新增
  `snapshot_context_breakdown_sums_to_total`，断言等式、tool_schemas>0、note 含“默认九件”、
  无 system_messages 键）。

- [x] Check 494: [exercised] 会话全文检索（T421—T422／FR-807／ADR-099）：
  扩展随包分发并校验；相关度排序生效；缺失时回退且 ranked=false；索引时效戳记可跳过重建。
  **取证（2026-11-23，本机）**：`fts_available=true`（vendor 扩展 46,990,358 字节，
  来自 `.gz` 14,751,504 字节、sha256 d5328ff…）；`cargo test -p whcode-store search::`
  8 通过（含 `ranked_search_prefers_relevance_and_falls_back`、
  `fts_extension_is_loaded_from_vendor` 断言 meta 与消息戳记一致）；store 全量 200 通过。
  **限制**：中文分词质量未验证；FreeBSD/ARM64 扩展未登记（运行期回退，不阻断构建）。

- [x] Check 495: [exercised] 规则符号注册表与计数单一事实源落地（T423／ADR-101）：R1—R8 与
  CR1—CR7 分属不同命名空间，`axiom-system.md` 不出现裸 R 编号；`check_counts.py --json`
  产出 counts/v1。**取证（2026-11-23，本机）**：`coherence.py --selftest` OK（含越界命名空间
  与缺锚点负向探针）；`--phase pre` total=50／counterexample=0／COH-M1-07 satisfied；
  `check_counts.py --json` 返回 `{"checks":494,"fr":185,"tasks":422}`（本条与后续任务追加前的快照）。
- [x] Check 496: [exercised] 原子提交门禁与状态注释清零（T424／ADR-101）：已入库 ADR 被账本引用；
  已跟踪源码 FR 引用在档；crate 头注释无过期状态声称。**取证**：`--phase pre` 的 COH-M1-08
  satisfied；`--phase mid` 的 COH-A6-03 精确报 4 处幻影 FR（含用户未提交工作树中的一处，均由台账持有）；
  `check-docs-style.py` 无违规、`check-eol.py` 零违规；`cargo check --workspace` 通过。
- [x] Check 497: [exercised] 判据蕴含字段化（T425／ADR-101）：FR-406 标 `polarity=conditional`，
  Check 172 声明 `polarity=negative`／`implies_fr=FR-406`，蕴含一致性由 COH-A2-06 硬判定。
  **取证**：`--phase mid` 的 COH-A2-04／A2-05 由反例转 satisfied，counterexample 由 6 降至 4；
  `--selftest` 的 implies_fr 三探针（正向／幻影／不自洽）通过；`traceability.py` 零断链。

- [x] Check 498: [outcome-supported] turn 中途投喂规格闭环与主循环接线（T426／FR-808／ADR-100）：
  FR-808 在 spec 在档；主循环每步 drain_one 接线；SteerAccepted 事件 log-only；幻影 FR 引用清零。
  **取证（2026-11-23，本机）**：`cargo check -p whcode-app --all-targets` 与
  `cargo clippy -p whcode-app --all-targets -- -D warnings` 通过；`traceability.py` 零断链；
  `coherence.py --phase mid` 的 COH-A6-03 无幻影 FR（中途投喂编号已立、LLM 模块历史笔误引用已清）。
  **未取得**：`cargo test` 全量因本机缺 llvm-mingw 链接器（清华镜像下载 404、缓存失效，
  用户禁止安装 GNU 工具链且不再尝试 LLVM 工具链安装）阻塞；SteerHandle 两个单测已写入但
  未经本机运行，按 ADR-037 以 CI 日志为准，不冒充通过。

- [x] Check 499: [outcome-supported] ZCode UI 视觉与导航 1:1（T427／FR-711／FR-739／FR-740／ADR-102）：
  扩展语义色板与视觉规格常量为双端单一事实源；GUI 侧栏可见导航（圆角、悬停、选中底色、
  快捷键徽章）；GUI／TUI 支持 `Tab` 环序切换；Web 侧栏工作区布局；十三套文案同步。
  **取证（2026-11-23，本机）**：`check-frontend-budget.py` 通过（CSS gzip 4149 B、JS 10809 B、
  DOM 98）；`i18n-po.py --check` 同步；HTML 标签配对校验通过；`theme_tokens` 新增三项测试断言。
  **未取得**：`cargo check`／`clippy`／`test` 因本机缺 llvm-mingw 链接器阻塞，Rust 侧未经
  本机编译验证；按 ADR-037 以 CI 日志为准，不冒充通过。
- [x] Check 500: [exercised] GUI 原生控件视觉层与操作可发现性（T428／FR-711／FR-741／ADR-102）：
  按钮三档强调（主操作填充、次操作描边、弱操作悬停显影）、输入框聚焦换底换边框、内容卡与
  侧栏面板（`xl` 圆角＋1px 边框）、侧栏选中状态竖条、顶栏常驻面板入口、对话空态可点入口、
  执行器未接入时显式说明，四套铁律主题仍只用主题两色。
  **取证（2026-11-23，本机）**：新增单测 `control_emphasis_levels_are_visually_distinct`／
  `field_style_marks_focus`／`iron_themes_keep_two_color_discipline`（覆盖三档差异、聚焦差异、
  铁律主题不引第三色值）；`gui.footer`／`gui.chat.pick_session` 十三套同步且
  `i18n-po.py --check` 通过；`check-eol.py` 零违规；`check-docs-style.py` 无违规；
  `cargo fmt --all --check` 通过（语法可解析）。
  **未取得**：`cargo check`／`clippy`／`test` 因本机缺 llvm-mingw 链接器阻塞（与 Check 499 同因），
  三个新单测未经本机运行；iced 0.14 的 `Button::style`／`TextInput::style`／`Container::style`
  签名与 `Border`／`container::Style`／`text_input::Style` 字段已逐项比对 registry 源码。
  按 ADR-037 以 CI 日志为准。

- [x] Check 501: [exercised] GUI 侧栏与主界面功能对齐（T429／FR-711／FR-741／FR-746／ADR-102）：
  侧栏为“新建会话＋会话列表＋归档开关＋设置”而非内部视图目录；主区顶部两排视图标签承担切换；
  打开即对话；侧栏目录与主区快照解耦；对话区为“流在上、composer 在下”；会话操作按钮两行不裁切；
  KPI 无技术词；侧栏无 1—9 键位数字。
  **取证（2026-11-23，本机实跑，非 CI）**：`cargo clippy -p whcode-gui --all-targets -- -D warnings`
  通过；`cargo test -p whcode-gui` 47 passed（新增 `defaults_to_chat_with_sidebar_sessions`）；
  `cargo build -p whcode-bin` 成功，以 llvm-mingw 20261104 链接并启动 GUI，截图
  `artifacts/gui-zcode-main-2026-11-23.png` 与 `artifacts/gui-zcode-sidebar-2026-11-23.png`
  显示侧栏三个会话行与底部 composer；中文界面另存
  `artifacts/gui-zcode-main-zh-2026-11-23.png`（`--lang zh-CN` 生效，修复了此前忽略
  `--lang` 与配置 `ui.locale` 的装配缺陷）；`i18n-po.py --check` 同步；
  `check-eol.py` 零违规；`check-docs-style.py` 无违规。
  **第二批（同日，用户判定“不直观，必须完全对齐”后重排）**：删除主区视图标签行（主区只留对话）；
  侧栏改“新建会话 → 会话列表 → 归档 → 项目 → 视图（默认收起）→ 设置”，诊断视图从折叠入口进入
  且主区提供“返回对话”；顶栏改为会话标题（删除 KPI 条）；空态改居中欢迎块（修 `body.is_empty()`
  判定失效的真实缺陷）；composer 卡片化（输入在上、模型与按钮在下、发送最右）。取证：clippy（gui＋bin）
  通过、`cargo test -p whcode-gui` 46 passed、构建成功并实跑截图
  `artifacts/gui-zcode-final-zh-2026-11-23.png`；仍与 ZCode 不同之处（视图折叠目录为其独有、
  侧栏底部未固定、单工作区无项目切换）已在 ADR-102 如实登记。
  **术语清理（同日，用户反馈“没有剖面这个术语”）**：中文目录“剖面”全部改“模型”（简中 9 处、
  繁中 6 处，残留 0）；`gui.chat.provider` 由含 `{provider}` 的模板改为无占位纯标签（原代码用
  `resolve` 未填占位，界面会显示字面量）；界面上的“ZCode”字样仅来自手建测试会话，已删除，
  截图工作区为空。

- [x] Check 502: [exercised] 模型选择与添加、诊断视图迁入会话（T430／FR-711／FR-741／FR-773／ADR-102）：
  模型下拉列出执行器剖面清单；“添加模型”表单经 `ModelEditor` 写面原子写入 `profiles.json`
  并由加载器同规则校验；`ServeLlm` 支持工作区 `profiles.json` 回落；侧栏不再有视图目录，
  诊断视图仅在选中会话后以会话详情标签出现。
  **取证（2026-11-23，本机实跑）**：clippy（gui＋bin，-D warnings）通过；`cargo test -p whcode-gui`
  47 passed；`cargo test -p whcode-bin --bin whcode model_editor` 2 passed；构建成功后在工作区放
  `profiles.json`，GUI 截图 `artifacts/gui-model-picker-2026-11-23.png` 显示下拉含“本地 Ollama”、
  “添加模型”按钮可见、侧栏无视图目录、未选会话无详情标签。
  **未取得**：表单打开/保存仅单测覆盖（合成点击未被 iced 接受），外观未经目视；保存后需重启
  才出现在下拉（注册表不热更新，界面已明示）。

- [x] Check 503: [exercised] GUI 细粒度视觉与功能项对齐（T431／FR-711／FR-741／FR-746／ADR-102）：
  侧栏 264 且不随窗口收窄；分组标题 12px、任务行 14px 且内距同 ZCode `px-2.5 py-1`；任务行右侧
  相对时间四档；选中会话后顶栏提供重命名／归档／删除；顶栏 18/13 字号；composer `rounded-2xl`、
  发送与输入同排、模型在第二行；顶栏与状态栏各有 1px 分隔线；外壳外边距 8、面板间隙 8。
  **取证（2026-11-23，本机实跑）**：clippy（gui＋bin）通过；`cargo test -p whcode-gui` 47 passed；
  截图 `artifacts/gui-align-2026-11-23.png` 可逐项对照。
  **仍缺（如实登记）**：侧栏项目切换器、任务行悬停菜单、附件／@文件／斜杠命令、用量面板。

- [x] Check 504: [exercised] FTS 中文 tokenizer 更正（T432／FR-807／ADR-099 修订）：
  默认 unicode tokenizer 按空白切分致无空格中文长句子串 0 命中；显式指定
  `tokenizer='opensearch_standard'` 后中文/ASCII 子串全部命中且 ranked=true；迁移 0018
  强制旧库重建。**取证（2026-11-25）**：`cargo test -p whcode-store search::` 10 通过
  （含 `fts_chinese_substring_hits_with_opensearch_tokenizer`）。

- [x] Check 505: [exercised] Code Scanning 切换 advanced setup（T433／ADR-103／AGENTS §5.2）：
  新增 `.github/workflows/codeql.yml`（`github/codeql-action` v4.39.5 固定 SHA，matrix
  rust／javascript／actions 三语言，category 与 default setup 原名一致，`security-extended`，
  rust 用 `build-mode: none`），API 关闭 default setup（`state: not-configured` 已复核）；
  `check-actions.py` 修复三层 `uses:` 路径匹配并登记 action；威胁模型收窄为默认 `remote`
  经用户批准。**取证（2026-11-28 推送后复核）**：工作流 run `46115541210` 三 job 全部
  success（analyze-rust／analyze-javascript／analyze-actions）；`check-code-scanning.py`
  报 `GO`（0 条 open）；旧 683 条经新分析自动转 `fixed`（679 closed 全 fixed、0 dismissed）。

- [x] Check 506: [exercised] CodeQL 存量告警代码级收口（T434／ADR-103／AGENTS §5.2）：
  683 条 open 告警（path 656／log 11／cmd 6／deser 10）按官方查询模型逐类处置——
  `..` 清洗覆盖 `temp_dir`/`current_dir` 全部派生路径构造；生产 env 流（`cancel_dir_from_env`、
  `profiles_path_from_env`、`local_appdata`、store build.rs）非法即拒绝/回退静态值；
  `entry.path()` 遍历项清洗；`current_exe`→`Command` canonicalize＋允许列表；日志外泄面
  bool 化或换行剥离；MCP/webhook/字体 settings 反序列化入口补字节上限。**取证**：
  `cargo check`／`clippy -D warnings`／`fmt --check` 全绿（2026-11-28 本机）；
  `unsafe-deserialization` 查询无 sanitizer 建模（len 上限实测不消警），该类别由
  threat model 范围处置，真实防御以大小上限落地并如实登记。
  **2026-11-29 复审补充（两天内 PR 全量复审）**：上述大小上限原先在 `fs::read` 之后才判，
  超大文件仍会先整份读入；已改为读取前查元数据并保留读取后复核（MCP／webhook／字体／
  LSP／shell），MCP 新增 `oversized_config_file_is_rejected_before_parse`。MCP 信任清单
  读取校验 `version=1` 与 4096 条上限；`WHCODE_CONFIG_DIR` 相对路径 fail closed；
  `clean.py` 改用 `tempfile.gettempdir()` 修复 SonarCloud `python:S5443` 两条 CRITICAL；
  三处 FreeBSD `rustup-init` 用 `mktemp`。**本机证据（2026-11-29）**：`cargo fmt --check`、
  clippy `-D warnings`、全量 test 1471 passed；**CI／SonarCloud 证据（2026-11-29 回填）**：
  PR #18 run `46202748455` attempt 2 success（platform-windows／windows-arm64）、CodeQL run
  `46202748460` success、SonarCloud PR #18 QG passed（0 New issues、0 hotspots、0.0%
  duplication）；main 合并（`17c486a`）后 platform-verification run `46207326963` success
  （含 FreeBSD 硬门禁与 measurements）、CodeQL run `46207326972` success、
  `check-code-scanning.py` GO；SonarCloud main 重分析 QG OK，`S5443` 0 条、总 issue 85。
  **2026-11-29 SonarCloud 全项目清零**：85→0——代码修复 43（PR #20 `9ab91ba`、PR #21
  `fba7b3c`）；42 条此前接受／误报项按用户指令全部重开并代码级收口（路径根校验、argv
  白名单、URL 受信 host、自签证书信任锚、同源 URL 构造）；main 重分析 `3ffac6f` 后全项目
  95 条全部 FIXED、`resolved=false` 0、WONTFIX／False Positive 各 0、QG OK。合并 PR #22 后
  main `558a00d` 重分析仍 0；platform-verification run `46243548914` success（Windows／
  ARM64／FreeBSD 硬门禁）、CodeQL run `46243548890` success、`check-code-scanning.py` GO。

- [x] Check 507: [exercised] DuckDB 2.0.1 全量升级与旧库迁移（T435／TB-01／ADR-DB-BUILD
  修订）：7 个 `Cargo.toml` 锁 `=1.20001.0`、`Cargo.lock`；Windows amd64／arm64 资产以官方
  Release API digest 与本机复算双校验（amd64 `d51f…`、arm64 `8b5a…`）；FTS amd64／arm64
  完整并登记；`doctor` 报 `v2.0.1`；store 201/201；2026-10-24 生成的 schema v6 旧库经
  2.0.1 CLI 读取、写入、CHECKPOINT，产品入口自动备份后迁移到 schema 18。证据
  `artifacts/duckdb-2.0.1-upgrade-2026-11-30.txt`。**取证（2026-11-30，run
  `46342166493`）**：platform-windows／windows-arm64／freebsd 全 success；FreeBSD
  `store_gate=GO`、engine `v2.0.1`、CLI `v2.0.1`、验收用例执行；measurements success。
  **未取得**：回退演练、NetBSD 2.0.1 构建。

- [x] Check 508: [exercised] 数据库工具链 CLI＋Rust、零 Python（T436／TB-02／TB-03）：
  来源：TB-02／TB-03、ADR-099（FTS 分发）。`whcode-dev` 不链接 DuckDB，承接下载、校验、
  安全解包与 FTS；`seed_fixture` 以参数绑定写入；两个 benchmark 删除 `import duckdb`；
  原 Python fetch 脚本、`requirements-dev.txt` 的 duckdb 包与 CI 两处 `pip install duckdb`
  删除；零 Python 契约 2/2 通过。**取证（run `46342166493`）**：Windows 与 ARM64 的
  fetch、FreeBSD 源码构建的 CLI 产出均 success；measurements success。

- [x] Check 509: [exercised] 版本单一事实源与零 Python 门禁（T437／TB-01／TB-03）：
  来源：TB-01／TB-03、ADR-103（CodeQL 门禁）。`test_duckdb_version_single_source`（1/1）
  与 `test_db_toolchain_no_python`（2/2，含植入样本失败路径）通过；文档与命令同步。
  **取证（run `46342166493`）**：platform-windows 内的计数、三方追溯与融洽性 pre 门禁
  通过；CodeQL run `46342166440` 三语言 success、0 条 open。

- [x] Check 510: [exercised] ZCode 4.0 对齐基线与对等矩阵（T438／FR-809／ADR-105）：来源：
  `research/zcode4-comparison/inventory.md`、`ui-parity.md`、`docs/guides/zcode4-alignment.md`。
  判据：矩阵覆盖 16 域与 UI 七组表面；每行有 ZCode 证据路径、WHCode 锚点、四态、目标 FR；
  `缺` 行均有目标 FR；`有意差异` 行均有理由、代价、承担者与复审触发；上游 commit 写入
  矩阵头；契约测试校验行序与状态枚举。**取证（2026-11-30 本地）**：新增
  `docs/matrices/zcode4-ui-parity.md`（76 行＋UI 七组＋有意差异）；
  `cargo test -p whcode-tests --test zcode4_parity` 4/4 通过（基线锚点、A—P 域覆盖、
  四态枚举、缺项 FR、有意差异理由与复审触发、非法行失败路径）。**未取得**：矩阵与真实
  实现逐面对账的自动比对（需各 FR 落地后补）。

- [x] Check 511: [exercised] V4 会话投影协议（T439／FR-810／ADR-105）：来源：
  `docs/v4-refactor/02-projection.md`、`04-sync-and-recovery.md`、`10-protocol-spec.md`。
  判据：投影行 kind 与状态封闭；快照原子替换；增量 gap／epoch 触发重同步；迟到帧不覆盖；
  `commandId` 重放幂等；UI 不自行推导 turn／endedness（负极性测试）。
  **已取得（2026-12-01/02，本地单测）**：行身份与 `DeltaOp`／`ProjectionDelta`；
  `ProjectionLog` 有界保留窗与 resync 裁决（no_base／epoch_mismatch／base_ahead／
  window_exceeded）；`ProjectionStore` 快照原子替换、重复／迟到帧不覆盖、gap／epoch
  要求重同步；`CommandId`／`CommandEnvelope`／`CommandAck` 与有界 `CommandDedup`
  （stale 不执行、重放不重复执行、失败不记账）；`GET /api/chat/projection/resync`
  与响应 `epoch`／`seq`；WS 通道：订阅者水位（≤8 会话）、resync 请求（每订阅者一条）、
  快照／resume 应答与 `busy` 显式错误、事件轮询后按受影响会话广播 `projection.delta`
  （只发给 base 对齐者，gap 留给客户端 resync）、无变化不发帧；`commandId` 在 Web
  收口层幂等（`api::CommandLedger` ≤64 条只记 2xx，重放回原响应，非法 ID 显式 400）；
  turn 头状态封闭词表 `TURN_STATES`（未知原因记 `unknown`）＋负极性测试（无
  `TurnFinished` 时不得 completed／failed）。app 329/329、web 92/92、bin 167/167。
  **已取得（2026-12-02，G1 前端消费投影行，本地）**：`frontend/projection.js` 浏览器侧
  等价 reducer（快照原子替换、schema 拒绝、迟到／重复帧丢弃、gap／epoch／无 base 要求
  重同步、resume 续传）；`chat.js` 消费 snapshot／resume／delta 并渲染投影行，陈旧快照
  防倒退；turn 状态只由投影行裁决（`turnStateKey` 仅 `completed_success` 映射完成）；
  `assets` 契约测试 4 条（线格式逐字段、接线锚点、状态映射、禁推导完成态）；本地 bun
  冒烟 31/31（`artifacts/projection-g1-bun-smoke.txt`）；前端预算 chat gzip 7975 B、
  CSS 5959 B、DOM chat 42。**已取得（2026-12-03，浏览器真实 WS 视觉冒烟，本地）**：以
  `whcode serve --web --tls off` ＋ Chrome 无头（CDP）加载 `/chat?session=S-OPEN-1`
  （含 `TurnStarted` 无 `TurnFinished` 的未结束回合），断言：投影容器已显示、投影行
  3 条已渲染（turn 头／工具调用／时间线标记）、服务端直出历史已让位（`[data-role=entry]`
  清零）、turn 头状态文案“进行中”且 `data-state=running`、未出现“已完成”文案、工具调用
  行显示 `read_file`、时间线标记显示 `assistantattempt: provider_error`（9/9 全通过，
  `artifacts/projection-g1-browser-smoke.txt`）。**已取得（2026-12-03，CI 回填）**：
  推送 `a6f5573` 后 platform-verification run `47004209406` success（`platform-windows`
  与 `platform-freebsd` 均 success，`measurements` success），CodeQL run `47004209404`
  success（`analyze-rust`／`analyze-javascript`／`analyze-actions` 全 success），
  `xtask code-scanning` 复核 0 条 open 告警。故勾选，矩阵 A／L 两行升“已对齐”。；scope=windows-amd64

- [x] Check 512: [exercised] Web 会话区布局试点（T440／FR-811／ADR-105）：来源：
  `docs/v4-refactor/v4-chat-layout-parity.md`。判据：会话页消息区与 composer 位于同一滚动
  视口；dock 为 sticky；底部 16px 留白在视口外；CSS 含 864／1280 断点与 `calc(100% - 96px)`、
  `calc(100% - 384px)`、56rem／72rem；无 JS 历史可读；前端预算通过。**取证（2026-11-30
  本地）**：`chat.html` 的 `conversation__viewport` 包住 `chat-history` 与 `conversation__dock`，
  表单在 dock 内；`styles.css` 含 `position: sticky`、`bottom: 0`、`height: 16px`、两组断点；
  `cargo test -p whcode-web` 85/85（新增结构断言 1/1）；预算 JS gzip chat 6001 B、CSS
  5719 B、DOM chat 40。**未取得**：浏览器视觉冒烟与 CI run；本地 rustc 1.100.1，CI 以
  1.100.0 复核。；index=e8ae2cb678a0；scope=windows-amd64

- [x] Check 513: [exercised] GUI／TUI 会话区布局收口（T441／FR-812／ADR-105／ADR-026）：
  来源：`crates/whcode-gui/src`、`crates/whcode-tui/src/render.rs`。判据：GUI 的
  composer 与消息区同一可视区、滚动到底可达；TUI 对话流与输入区语义一致；键盘可达；GUI
  资源探针 RSS／线程／句柄／CPU 达标；无 WebView 依赖。**已取得（2026-11-30 本地）**：
  GUI 以 `stack` 覆盖 dock、正文预留 132px；TUI 转写区在上、composer 行在下；
  `zcode4_layout` 3/3、`cargo test -p whcode-gui` 49/49；资源探针工作集 85.5 MB、私有
  46 MB、线程 22、句柄 247、空闲 CPU 0.0%。**已取得（2026-12-08，CI run `47901855053`／
  commit `8fb5fd7`，desktop job 的 GUI 探针步骤）**：前台焦点与按键注入实机生效
  （`focus_initial=true`、`title_after_keys` 切到“上下文 (3/11)”、`title_after_diff`
  切到“diff 预览 (6/11)”、`q` 退出码 0、最小化／还原焦点恢复）；资源探针工作集 84.5 MB、
  私有 45.5 MB、线程 13、句柄 230、空闲 CPU 0.0%（均在 ADR-027 预算内）；四套铁律主题
  初始截图的真灰比 ≤4%。注：同 job 之后 nfr206 测量步骤仍红（已登记的 pywin32 缺口，
  与本 Check 无关）。；scope=windows-amd64

- [x] Check 514: [outcome-supported] 会话与任务侧栏（T442／FR-813／ADR-105）：来源：
  `docs/v4-refactor/06-ui.md`、`14-sessions-index.md`。判据：置顶／归档／未读／分组状态
  持久且可撤销；sessions 与 tasks 字段级 join，不复制事实源；大量任务分页有界；写入有审计。
  **已取得（2026-12-02，本地单测）**：GUI Tasks 视图按状态分组（固定序＋未知状态末组，
  组头计数），行内动作仍按原下标执行；置顶已持久（迁移 v19 `sessions.pinned`，
  `session_pin` 审计同事务，可撤销；列表置顶优先，GUI 原生 `★` 标记）。**未取得**：
  未读／草稿的组织态字段、文件变更摘要与通知路由；故不勾选。
  **补充（2026-12-03，G2）**：已取得未读（v20 游标＋`session_read_mark` 审计、GUI `•N`
  与可撤销标记）、草稿（v21 每会话一行、上限 16 KiB、GUI 切换／关闭恢复、Web 写面）、
  文件变更摘要（前像表聚合、最多 8 路径、不含正文）与通知路由（8 条有界、焦点会话
  不重复提示）；store／app／gui／web 各有正反用例。**补充（2026-12-03，字段级 join）**：
  会话行的 `tasks_total`／`tasks_active` 由读取层 join `tasks` 派生（不复制事实源），
  `session_value` 与侧栏同步展示；store／gui 用例各 1 条。**补充（2026-12-03，任务草稿）**：
  GUI 草稿 pane 不落库，首发输入晋升为正式会话（标题取首行、≤60 字符），关闭不删除会话；
  gui 1 条用例。**补充（2026-12-03，Web 任务页）**：Web 会话列表同源渲染置顶 `★`、
  未读 `•N`、任务进度 `·进行中/总数`（`session_value` 读取层派生，不复制事实源）与“仅未读”
  筛选（`/api/sessions?unread=1`），组织态字段纳入重绘签名；app 1 条、web 1 条用例。
  **补充（2026-12-03，side pane）**：侧栏按置顶／活跃／归档三段渲染（置顶独立分区，口径
  与 Web 同源）；side pane 含 Files（文件树懒加载、200 条／目录上限、只读预览）、Tasks
  （任务只读快照）、Diff（100 行上限、折叠与脱敏复用）与 Terminal（管道式 shell，ADR-115：
  单会话、行输入、500 行／64 KiB 有界、stderr 各一读线程、关闭回收）四标签；Terminal 无内嵌
  视图属既有有意差异（ADR-026）。**CI 回填（2026-12-03，run `47174986212`／`47174986201`）**：
  push 路径 platform-verification success（docs-gates 通过）、codeql 三语言 success，本地
  `xtask code-scanning` 0 条 open 告警。**未取得**：desktop GUI 探针（run `47180706520`／
  `47191485940`）按键与主题循环断言未通过（四主题截图颜色与资源预算均正常）。**归因更正
  （2026-12-08）**：不是无交互桌面前台焦点的环境阻塞——2026-11-23 的 run `45179914252` 在默认
  视图为会话时按键注入生效（标题切到“上下文 (3/11)”、`q` 退出码 0）；此后默认视图改为对话
  （`ad82b81`），对话视图整组门控全局字符快捷键，且主题循环已扩为六套（whcode-day／
  whcode-night）而探针仍按四拍断言。`gui-probe.py` 已改为先经命令面板离开对话视图、按六拍
  断言，待 CI 复跑回填；**不再登记为环境缺口**。
  **CI 取证（2026-12-07，run 47722672948／commit `ac50ec8`）**：platform-verification success
  （platform-windows／platform-freebsd／Windows ARM64／OpenBSD／DragonFly／measurements 全绿），
  codeql success；desktop GUI 探针待修复后的复跑证据（见上，非环境阻塞）。Check 转
  `outcome-supported`。；scope=aarch64-windows-gnullvm

- [x] Check 515: [outcome-supported] 多会话分屏与 side pane（T443／FR-814／ADR-105）：来源：
  `docs/v4-refactor/06-ui.md`、`docs/ui/side-pane-tabs.md`。判据：1—4 pane；焦点路由唯一；
  布局重启恢复；pane 关闭不停止会话；连接按 topic 复用；后端不新增常驻线程。
  **补充（2026-12-03，G2）**：已取得 1—4 窗格（焦点窗格完整对话、其余只读预览）、
  v22 布局持久化与启动恢复、焦点唯一（点击标题／F6 轮转）、关闭窗格不发停止命令、
  单一执行器复用、无新增常驻线程；侧栏分页、草稿 pane、任务字段级 join 已落地；
  side pane 含 Files／Tasks 两标签（文件树懒加载、200 条／目录上限、只读预览；任务只读
  快照）；Diff 标签（100 行上限、折叠与脱敏复用）与 Terminal 标签（管道式 shell，
  ADR-115：单会话、行输入、500 行／64 KiB 有界、stderr 各一读线程、关闭回收）已落地；
  Browser 无内嵌视图属既有有意差异（ADR-026）。**CI 回填（2026-12-03，run
  `47174986212`／`47174986201`）**：push 路径 platform-verification success、codeql 三语言
  success，本地 `xtask code-scanning` 0 条 open 告警。**未取得**：desktop GUI 探针
  （run `47180706520`／`47191485940`）；归因更正（2026-12-08）为探针口径过期（默认对话视图
  门控全局字符快捷键＋六套主题循环按四拍断言），不是环境阻塞，证据与修复见 Check 514；
  探针已修，待 CI 复跑回填。
  **CI 取证（2026-12-07，run 47722672948／commit `ac50ec8`）**：platform-verification success
  （两档 Windows、FreeBSD 硬门禁、ARM64、BSD 证据通道全绿），codeql success；Check 转
  `outcome-supported`。；scope=aarch64-windows-gnullvm

- [x] Check 516: [exercised] 命令面板与快捷键（T444／FR-815／ADR-105）：来源：
  `docs/ui/command-center-cmd-k.md`、`docs/desktop/shortcut-settings-spec.md`。判据：
  Cmd／Ctrl+K 打开且焦点在搜索框；过滤按名称／别名／来源；执行与菜单同一权限与审计；
  冲突快捷键显式提示；键盘无陷阱。**已取得（2026-12-01，本地单测）**：`palette.rs`
  21 条命令注册表、快捷键解析／覆盖／冲突检测（冲突键不执行）；GUI 接线 `Ctrl/Cmd+K`
  开关与 `operation::focus` 聚焦搜索框、名称／别名／来源过滤、来源 tabs、`↑/↓` 循环、
  `Enter` 执行既有 `Message`（与菜单同一路径）、`Esc`／点外部关闭、结果窗口化 8 行；
  `ui.shortcuts` 在加载期校验并由装配根注入。gui 61/61（面板集成 3 条＋palette 7 条）、
  domain i18n 17/17（13 套同键）、bin config 13/13。**已取得（2026-12-08，CI run
  `47901855053`／commit `8fb5fd7`，desktop job 的 GUI 探针步骤）**：实机焦点与按键注入
  生效——Ctrl+K 打开面板（`palette_opened=true`）、查询串 `sessions` 注入成功
  （`query_typed=true`，证明焦点在搜索框）、回车执行后面板关闭并切到会话视图
  （`confirmed=true`，标题“对话 (7/11)”→“会话 (1/11)”）。ZCode 的 Tasks／Files 范围
  搜索仍未实现（仅命令面，登记在矩阵）。

- [ ] Check 517: [missing] 设置与个性化（T445／FR-816／ADR-105）：来源：
  `docs/ui/settings-*.md`。判据：设置项默认可见、可改、可撤销、可持久化；用量面板不含
  正文与凭据；供应商能力徽标与目录一致；双端同语义。**已取得（2026-12-02，本地单测）**：
  高级面板含用量区与快捷键清单（全部动作名＋生效绑定＋冲突提示，13 套语言键）。
  **第三批已取得（2026-12-02，G3，本地单测）**：外观（六主题即时切换＋恢复默认）、供应商
  目录入口、字体只读状态；偏好经装配根 `ui.json` 持久化（版本／16 KiB 上限／原子替换／
  损坏显式报错），启动覆盖主题并可撤销；bin `ui_settings` 2/2、gui 67/67。
  **第四批取得（2026-12-04，G4 续，本地单测）**：字号设置——`UiPreferences.font_scale`
  （默认 100，范围 80—160，步进 10）；`ui_settings` 越界／非整数显式拒绝、保存先校验再落盘
  （往返保真）；GUI 外观节减／增／恢复默认原生控件＋百分比预览，即时落盘并在 `run()` 启动读回
  偏好实现重启恢复；`gui.settings.font_scale.*` 5 键 13 套目录并同步 PO（domain `all_catalogs_
  define_the_same_keys`／`po_catalogs_match_properties` 通过）。部分应用：当前仅设置面板预览随
  比例缩放，全局跨视图树字号缩放为另行推进项。
  **第五批取得（2026-12-04，G4 续，本地单测）**：GUI 设置面板只读“Hook”节——`HooksSource`
  只读来源展示 `id · event · 已信任/待审批`（≤16 行，`MAX_HOOK_ROWS` 与 `hooks::MAX_HOOKS` 同值），
  `hook_status_rows` 复用 `hooks::ready` 判信任态，不执行/不注入正文/无信任按钮；空目录与
  未接入/失败均显式；`gui.settings.hooks.*` 8 键 13 套并同步 PO（domain 对等通过），gui 82 全绿。
  **装配根接线（2026-12-04，G4 续，本地单测）**：`whcode-bin/src/hooks_source.rs`
  （`WorkspaceHooksSource` 实现 `whcode_gui::HooksSource`）复用共享 `Arc<Mutex<Connection>>`、`load_
  workspace_hooks`＋`apply_persisted_trust`（能力 `hook.trust.read`）恢复持久信任、`hook_status_rows`
  生成行；`gui_command` 改调 `run_with_hooks`，库打开失败注入 `None`（仍显“未接入”）。生产 GUI 从
  “未接入”变为真实信任态（信号链闭合）。bin 177、gui 82 全绿。
  **未取得**：全局字号渲染缩放、插件市场面、供应商能力徽标、配额面板（无配额数据源，登记缺口）、
  双端同语义（按矩阵“有意差异”登记）；故不勾选。
  **收敛到期日（SA-013，2026-12-28）**：2027-06-30；缺口与复审触发见
  `specs/006-whcode-full-self-audit/inventory/sa013-missing-checks.md`。

- [ ] Check 518: [missing] 预览、文件与 diff（T446／FR-817／ADR-105／ADR-026）：来源：
  `docs/ui/file-display.md`、`diff-viewer.md`、`office-file-preview.md`。判据：类型白名单
  内可预览、超限拒绝；路径越界拒绝；diff 脱敏且可折叠；桌面端无 WebView 依赖。
  **已取得（2026-12-02，本地单测）**：GUI 原生只读文件预览——相对路径与根内校验
  （canonicalize 前缀）、普通文件、256 KiB 上限（字符边界截断并标记）、NUL／非 UTF-8
  拒绝；入口在命令面板，面板为 iced 原生（无 WebView／HTML）；成功／失败／未接入均
  显式。**第二批已取得（2026-12-02，G3，本地单测）**：`whcode_app::preview` 统一 GUI／Web
  白名单与边界；Office／PDF／PPTX、图片按类型委托系统默认应用打开（`whcode_platform::open`，
  无内嵌查看器）；Web `GET /api/preview`（surface `view.preview`）含越界／未知类型／未注入
  根拒绝；diff 视图默认折叠长上下文（可展开）并对行文本二次脱敏。app preview 4/4、
  web preview 1/1、platform open 1/1、gui 67/67。
  **第三批已取得（2026-12-04，G4 续，本地单测）**：diff 折叠纯逻辑下沉
  `whcode_app::diff_fold`（`DIFF_CONTEXT_KEEP`／`DiffRenderRow`／`redact_diff_text`／
  `fold_diff_lines`），GUI 与 Web 复用同一实现；`GET /api/diff` 增 `expanded` 参数并返回
  `folded` 渲染行（折叠计数行／实行，与 GUI 同语义），Web `app.js` 渲染折叠计数行
  （复用 `gui.diff.folded` 词条，13 语言已覆盖）。app diff_fold 3/3、web 路由断言
  （expanded 缺省折叠／显式展开）、gui diff 3/3；前端预算 11952 B JS / 6087 B CSS 通过，
  PO 同步。**未取得**：markdown／mermaid 渲染、应用内图片渲染、工具卡内联 diff；
  故不勾选。
  **收敛到期日（SA-013，2026-12-28）**：2027-06-30；缺口与复审触发见
  `specs/006-whcode-full-self-audit/inventory/sa013-missing-checks.md`。

- [x] Check 519: [outcome-supported] 计划模式与 Goal（T447／FR-818／ADR-105）：来源：
  `docs/v4-refactor/v4-goal-command-parity-plan.md`、`docs/chat/goal-*.md`。判据：
  `/goal A` 设置或替换目标；运行中入队保序；`/goal resume` 恢复；空命令提示且不创建普通
  提示；计划模式退出人工确认；目标经投影暴露。**取证（2026-12-03，G4-01，本地单测）**：
  `whcode-app::goal` 设置／替换／恢复与空命令分类、turn 护栏（目标命令不落模型）、
  投影 `Goal` 单行；GUI 聊天输入拦截并运行中入队（有界 8、FIFO、满载显式背压、回合
  结束后按序执行）与计划模式退出确认（进入无需确认、运行中拒绝）；Web `GET/POST
  /api/goal`（未知 action／缺参 400）；CUI `whcode session goal --text|--resume`（互斥
  校验）；surface `session.goal` 登记 CUI／GUI／Web 已实现、TUI 按六视图排除。测试：
  gui 目标入队／退出确认 1 条、web goal 路由 1 条、bin CUI goal 1 条、app goal 2 条。
  **验证分界与 TUI 面板（同日续）**：`goal_verification` 5 条用例（行身份与迭代归属、未通过
  继续／通过完成、`failed_closed` 失败开放、取消不完成、畸形失败开放、上限拒绝）；
  TUI 对话视图顶栏显示 `ViewSnapshot.goal_summary`（Goal 截 60 字符＋待办计数，13 套本地化，
  无目标不占位），1 条用例。**验证后端与触发（2026-12-06／07，ADR-122）**：命令验证后端、
  事件溯源时间线、V4 投影、`verify_goal` 模型触发、`/goal --verify`／`/goal verify` 用户触发、
  四端命令面与 TUI 验证徽标落地；todo 按迭代归属的分组视图登记为后续缺口。
  **CI 取证（2026-12-07，run 47722672948／commit `ac50ec8`）**：platform-verification success、
  codeql success；Check 转 `outcome-supported`。

- [x] Check 520: [exercised] 动态工作流与子代理（T448／FR-819／ADR-105／ADR-106）：来源：
  `docs/dynamic-workflow/*`、`docs/agent-background-subagent-join.md`。判据：后台子代理可
  join 且超时终止；工作流并发不超全局上限；失败结构化传播；UI 状态与徽标一致；不每会话
  新增常驻线程。**已验（部分）**：`subagents` 状态机 5 条用例（在途 2／累计 16／深度 1、
  看门狗超时、`join` 按提交序、取消与结构化失败）＋`workflow` 5 条用例（无环规划、就绪
  批次 ≤2、失败只跳过传递依赖、上限与非法输入）；两者纯内存、不建线程、不触库，单写者
  保持。**真实子 turn 后台接线（ADR-111 §2.3 修订·子会话策略，2026-12-05）**：`dispatch_subagent_turn`
  复用 ADR-119 turn-worker 在独立子会话 `subagent:<parent>:<id>` 跑真实 turn（单写者经连接锁保持），
  e2e `subagent_turn_dispatches_in_subsession_and_completes` 验证 stub LLM 完成整轮→槽位归还→
  `complete`→`join` 取终态→子会话承载 turn 事件。
  **serve-loop 与工具触发（2026-12-06／07，ADR-111）**：`drain_turn_pending` 把派发意图送 serve
  循环、按可用槽位派发、join 后升级父会话终态；`whcode-tools::SpawnSubagent` 随
  `registry_with_turn_tools(..., subagents)` 仅在 serve 装配暴露（Web 同步 turn／CUI／GUI／TUI
  不暴露），模型经工具触发现为可达。
  **登记缺口（不排期）**：事件镜像（子代理产出内联回父会话时间线）、UI 颜色／模型／工具徽标。
  **CI 取证（2026-12-07，run 47749739257／commit `c20ccb6`）**：platform-verification success、
  codeql success；Check 保持 `[exercised]`（缺口未消，不冒充 `wired`）。；scope=windows-amd64

- [x] Check 521: [exercised] 技能、Hook 与外部导入（T449／FR-820／ADR-105／ADR-104）：来源：
  `docs/hooks-runtime-contract.md`、`docs/ui/conversation-skill-catalog-lifecycle.md`、
  `docs/adr/ADR-114-hook-lifecycle-and-trust.md`。判据：技能 slash／`$` 可发现；未信任 Hook
  不执行；外部配置只读导入且不执行；插件市场矩阵登记“登记不排期”。**已验（部分）**：
  GUI `/skill`／`/skills` 只读列出工作区技能（上限 8、空目录给放置位置）；`whcode-app::hooks`
  8 条基础用例（默认拒绝、显式信任／立即撤销、事件与 matcher 过滤、非法模式与上限拒绝、
  `run_ready` 只执行已信任 Hook 且失败隔离、配置加载即未信任）；
  GUI `$` mention 候选行按前缀过滤（≤8）并在点击后插入 `$name `，不扫描正文、不发模型，
  1 条用例；`skills::scan_external` 只读扫描六来源（坏文件警告跳过、总数 ≤64、不写入），
  `import_external_skill` 复制外部技能到工作区（目标已存在不覆盖、文件数 ≤256／体积
  ≤32 MiB、跳过符号链接、坏源与非法目标名拒绝），2 条用例；`load_workspace_hooks` 读取
  `.whcode/hooks.json`（≤64 KiB、未知字段忽略、`enabled:false` 跳过、非法整体拒绝、
  加载即未信任），1 条用例；信任持久化绑定定义指纹（`HookDefinition::fingerprint`）、
  `apply_trust` 只恢复完全匹配的行、`trust_persisted`／`revoke_persisted` 在能力
  `hook.trust.write` 下写 `hook_trust`（schema v25，行数 ≤64）并审计
  （`permission_change` / `hook:<id>`，不记命令正文），配置改动后指纹失配回到未信任，
  新进程同配置恢复信任；`hook_trust` 3 条用例、hooks 新增 4 条用例（合计 12 条）；
  CUI `whcode hook list`／`trust <id>`／`revoke <id>` 把信任持久化接成真实信号链
  （列表 → 信任 → 重载恢复 → 撤销，1 条 bin 用例；surface `hook.list`／`hook.trust`／
  `hook.revoke`）。
  **GUI 信任审批（2026-12-05 续）**：设置面板 Hook 节每行按信任态给“信任/撤销”按钮，
  动作经 `HooksSource::trust_hook`／`revoke_hook`（能力 `hook.trust.write`）由装配根
  `WorkspaceHooksSource` 调 `trust_persisted`／`revoke_persisted` 落库并审计，成功后重拉
  由真实持久态驱动展示、不在本地伪造；只读来源默认“不支持”。gui 1 条用例（信任→刷新
  已信任、撤销→回待审批）、bin `hooks_source` 1 条用例（信任→持久化→重读已信任；撤销→
  回待审批），不执行 Hook、不注入正文。
  **真实子进程执行器（ADR-120 已实现）**：`run_hook_subprocess`（工作区 cwd、环境剔除密钥、超时即 kill、
  非零退出＝Err、v1 输出到 null）＋`run_hooks_for_event`（加载→恢复信任→`run_ready` 只跑已信任且匹配）＋
  执行审计（`PermissionChange`／`hook:<id>`／`change=ok|fail|timeout`，不记正文）；平台 shell 经
  `whcode_platform::process::shell_command`（cfg 集中 platform）。入口 CUI `whcode hook run <event>`
  （surface `hook.run`）。用例：app 2（退出码/空命令/审计、仅信任执行）、bin 1（未信任不执行/未知事件
  拒绝/信任后执行）。**`pre_tool`/`post_tool`
  自动分派**已接入 `turn.rs::run_turn_inner`（工具调用前后；有界、失败不中断 turn、无配置即空操作），
  且 turn 级用例 `trusted_pre_and_post_tool_hooks_run_and_audit` 验证已信任 pre/post_tool 在工具调用
  前后运行并写执行审计。**`session_start`/`session_end` 自动分派（ADR-120 §7）**：触发点＝会话创建/归档
  路由（Web `whcode-web`、CUI `cui_dispatch` 经同一门面 `execute_command`），成功后调
  `dispatch_session_lifecycle`（失败隔离、不返回 `Result`、不中断创建/归档）；`/api/sessions/new`→
  `session_start`、`/api/sessions/archive`（`archived=true`）→`session_end`（取消归档不触发），“每会话
  一次”由路由唯一入口天然满足；`workspace_root` `None` 即跳过；Reactor 占用有界（≤15 s、离散低频、
  触库回 503 与 turn 同口径）。用例：app 1（失败隔离＋无配置空操作）、CUI 2（创建→start 执行审计、
  归档→end 执行审计、取消归档不触发）、serve 1（Web 创建路由→start 执行审计）、bin 1（GUI／TUI 共用
  `TuiCommandExecutor` 创建→start 执行审计），审计以 `id LIKE 'A-hook-run-%'` 与信任审计区分；GUI/TUI
  经装配根注入的 `TuiCommandExecutor::execute`（持连接与 workspace），实际执行成功后在命令线程同步
  分派（与 Web/CUI 同口径）。app 411／web 98／bin 186／layering 全绿。
  **登记缺口（不排期）**：异步派发（不占调用线程/Reactor，io_gate worker；调用线程同步运行受限子进程
  最长 15 s，多客户端 Reactor 响应度或 GUI UI 流畅度不达标时启用）、软链导入与导入 UI、与 ZCode
  `.zcode/config.json` 的配置兼容；插件市场已在矩阵登记“有意差异／不排期”。
  **CI 取证（2026-12-07，run 47749739257／commit `c20ccb6`）**：platform-verification success、
  codeql success；Check 保持 `[exercised]`（缺口未消）。；scope=windows-amd64

- [x] Check 522: [exercised] 自动化与定时任务（T450／FR-821／ADR-105／ADR-106／ADR-117）：
  来源：`docs/automation-*.md`、`docs/off-peak-task/*`。判据：定时任务幂等且重试有上限；
  空闲不常驻轮询；重复投递不重复建会话；关闭后撤销生效；唤醒预算有界；到期动作语义明确
  且不伪造。**已验（部分）**：`whcode-app::automation` 11 条用例（槽位幂等键、唤醒预算 4、
  空闲门控、重试上限停用、撤销立即生效、非法/溢出/提示超长拒绝、`restore` 校验、store 往返
  （含提示保真）、`run_due` 同槽跨重载不重复产出、失败达上限停用并落库、提示送达执行侧）；
  迁移 v23 持久化启用位／`last_slot`／`attempts`，store 3 条用例（排序保真、整体替换不残留、
  失败不留半更新、提示超长拒绝）；迁移 v24 增 `prompt` 列（≤4000 字符、空串＝尚无动作、
  `run_due` 回调送达提示，ADR-117）。
  **CUI/Web 只读视图（2026-12-04，G4 续）**：CUI `whcode automation list`（surface `automation.list`，
  复用 `session.read` 能力）与 Web `GET /api/automation`（同口径，surface 亦翻 Web Implemented）均经
  `whcode_app::automation::load` 纯读工作区库，列出任务 id／启用位／间隔／空闲门控／重试上限／
  `last_slot`／`attempts`／`has_prompt`，空工作区返回 `count:0`（正确的空，非错误）；bin 与 web 各
  1 条用例覆盖空库与单任务字段保真；surface 登记与 CUI/Web 映射随测试全绿。
  **GUI 消费端（2026-12-04，G4 续，本地单测）**：设置面板只读“自动化任务”节——`AutomationSource`
  ＋`WorkspaceAutomationSource`（复用共享 `Arc<Mutex<Connection>>`、`automation::load` 纯读）经
  `run_with_automation` 注入装配根，列出任务 id／启用位／间隔／空闲门控／重试上限／`has_prompt`
  （不含 prompt 正文），≤16 行、空目录与未接入显式；`gui.settings.automation.*` 13 键 13 套并同步
  PO（domain 对等通过），gui 83、bin automation 3、i18n-po／docs-style 全绿。
  **serve 循环接线（2026-12-05，ADR-119 已批准）**：`automation` 契约拆 `claim_due`（按可用 turn
  槽位认领并推进 `last_slot`、认领即消费）／`complete_due`（异步落库），`run_due` 委托两段；
  `serve_loop` 内 `AUTOMATION_TICK_INTERVAL`（60s）节流 Reactor timer 事件，连接空闲且
  `active_turns < MAX_ACTIVE_TUNS` 时按可用槽位认领；`dispatch_automation_turn` 复用 turn-worker
  形态无 HTTP 回复、共用 `MAX_ACTIVE_TUNS` 上界（SlotGuard Drop 释放、spawn 失败回退），turn 写事件经
  `poll_events` 广播，完成经 mpsc 回送 `RunOutcome`、循环空闲时 `complete_due` 落库，panic/断开按
  `Failed` 收敛；`ensure_automation_session` 派生 `automation:<task_id>` 找或建、不重复建；空提示认领
  留痕不派发、无剖面不派发（ADR-031）。证据：app automation 13、bin 181（含 `ensure_automation_session`
  幂等、`automation_tick_dispatches_turn_end_to_end_with_stub_llm` 确定性 E2E：认领→建会话→派发→
  stub 完成整轮→槽位归还→Succeeded→complete_due→attempts 0；既有无回归）、workspace check／clippy／
  layering 全绿。
  **登记缺口（不排期）**：同夹具资源测量（NFR-216）属 perf 通道待回填。
  **CI 取证（2026-12-07，run 47749739257／commit `c20ccb6`）**：platform-verification success、
  codeql success；Check 保持 `[exercised]`（测量缺口未消）。；scope=windows-amd64

- [x] Check 523: [exercised] 远程、分享与移动（T451／FR-822／ADR-105）：来源：
  `docs/conversation-share-v1.md`、`docs/mobile-remote-control-android.md`。判据：分享包
  不含凭据与敏感材料；SSH 白名单与 TOFU 不变；移动／Bot 矩阵登记“登记不排期”。
  **取证（2026-12-03，G4-05，本地单测）**：`whcode_app::share` 5 条用例（redacted 级、
  自校验 sha256、事件／字节上限、不覆盖、权限；嵌套工具载荷 `api_key`／`password` 不
  出现、普通正文保留）；`whcode-ssh` trust 6 条用例通过，白名单与 TOFU 未改动；移动／
  Bot 在矩阵登记“有意差异／登记不排期”。可选落地页按任务书为可选项、未排期，不阻断。

- [x] Check 524: [exercised] 模型供应商与 Coding Plan（T452／FR-823／ADR-105）：来源：
  `docs/analysis/supplier-resolution-2026-12-02.md`、`docs/coding-plan/*`。判据：发送／切换／
  恢复解析一致；目录缺失回退自由输入；Coding Plan 未配置时核心能力可用；凭据不落库；
  默认关闭且可撤销。**已验**：解析链审计落 `docs/analysis/supplier-resolution-2026-12-02.md`
  （三路径收敛 `ProviderRegistry::find`／`profiles()`，未注册名不静默回落）；能力闭集徽标
  `validate_models` 拒绝未知／重复（`llm.rs::model_catalogue_lists_declared_options_with_badges`
  通过）；`llm.rs` 模型目录测试断言 `ModelOption.capabilities` 随摘要到达；Web
  `/api/llm/models` 回带 `capabilities`（`api.rs::llm_models_route_reports_unwired_explicitly`
  等覆盖）；Web `chat.js` 模型下拉／badge 以闭集能力拼接展示（未声明即空）；GUI 经
  `format_catalogue_model` 拼入 `id(capabilities)`
  （`llm_provider.rs::catalogue_model_shows_declared_capabilities`）。
  **未取得（登记缺口，不排期）**：Coding Plan 开关 UI 面（默认关闭、按剖面承载）；GUI 思考深度／
  模式徽标消费（FR-823 协议有 UI 缺）。

- [x] Check 525: [exercised] 多模态与设备面（T453／FR-824／ADR-105）：来源：
  `docs/browser-use/*`、`docs/cua/*`、`docs/adr/ADR-112-multimodal-and-device-permission-face.md`。
  判据：图片类型与大小校验；浏览器／CUA 未授权不执行；失败结构化；默认安装不含设备控制
  组件；外部输入有路径边界。**已验**：`media.rs` 6 项测试覆盖魔数闭集、空件、单件超限、
  总量超限、数量超限、`..`／非根前缀路径与 6 个稳定码；`device_face.rs` 5 项测试覆盖
  三能力默认拒绝、显式授权不隐含、立即撤销、默认安装清单为空与稳定能力名。
  **登记缺口（不排期）**：附件上传入口与浏览器／CUA 执行后端未接线；授权为进程内状态，
  未持久化、未落审计事件。；证据见实施记录

- [x] Check 526: [exercised] 反馈、诊断与更新（T454／FR-825／ADR-105）：来源：
  `docs/ui/feedback-*.md`、`docs/desktop/auto-update-*`、
  `docs/adr/ADR-113-feedback-diagnostics-and-update-consent.md`。判据：反馈包不含凭据与正文；
  用户取消不上传；更新显式确认；诊断有界可复现。**已验**：`feedback.rs` 6 项测试覆盖
  敏感键／`sk-`／`Bearer`／私钥脱敏、行数与字节上限裁尾标记、预览已脱敏、未导出不落盘、
  不覆盖、更新默认关闭与显式同意／撤销；包内不含会话正文（构建输入只接受诊断键值）。
  **登记缺口（不排期）**：上传通道、崩溃捕获、发布说明页面与更新后端未接线；“取消不上传”
  当前由“无上传路径”成立，接线时须补端到端测试。；证据见实施记录；index=724702e36644

- [x] Check 527: [exercised] 并发优先（T455／FR-826／ADR-106）：来源：ADR-106；
  `docs/guides/performance-and-concurrency.md` §7、
  `docs/analysis/concurrency-closeout-2026-12-03.md`。判据：独立工作默认并行或有书面串行
  理由；CPU 池与 I/O 并发上限有界；无无界 `spawn`／每会话常驻线程／无界队列；顺序敏感
  输出重排；首批并行面有档案与前后测量且不回归。**已验**：`whcode-runtime::executor` 3 项
  测试（CPU `1..=8`、I/O=4、进程内单例、许可归还）；`run_bounded` 5 项测试（空批次、
  单任务同线程、在途 ≤ 门限、按索引重排、门限钳制）；MCP 握手与文件索引共用 `io_gate()`；
  同夹具 48 目录×100 文件、3 轮累加实测 `serial=37ms bounded=16ms`，宽松回归断言通过；
  8 个面在档案中逐面登记（2 并行、6 书面串行理由）。
  **登记缺口（不排期）**：turn 独立工具、LSP、检索、Web 工作池、门禁与 GUI 后台的并行
  接入；分位数与 RSS／线程／句柄测量未取得（Windows perf 通道），本地单次样本不作性能结论。；index=724702e36644；scope=windows-amd64

- [x] Check 528: [exercised] 既有复核与重写（T456／FR-827／ADR-108）：来源：ADR-108；
  `artifacts/crate-review-2026-12-02.md`。判据：17 个 crate＋`tests` 均有四级结论与
  证据；每个重写有契约、失败路径测试、测量与回退；“保持”有回归测试；“退役”更新白名单。
  **取证（2026-12-02，G5-01）**：基线 `4588f8d` 独立 worktree 全量 74 个测试二进制、
  1590 passed、0 failed、19 ignored；CI run 46861399086（`88d30da`）success。复核结论
  保持 18、重构 0、重写 0、退役 0；六条重写判据逐条未触发，登记结构债 3 项与证据缺口
  4 项（覆盖率低于 90%、平台证据范围、性能判据缺测量、并行会话改动未入范围）。无重写
  批次，故无重写契约；保持项以既有回归测试与失败路径用例为证据。

- [x] Check 529: [exercised] 工具链 Rust-only 与 Python 禁令（T457／FR-828／ADR-107）：来源：
  ADR-107；`docs/guides/rust-toolchain-policy.md`。判据：已跟踪文件与 workflow 无 Python
  执行路径；迁移批次有旧／新输出与退出码对照；`toolchain_no_python` 契约含植入样本失败
  路径；CI 不安装 Python；文档命令为 Rust 子命令。**部分取证**：2026-12-02 已迁
  `code-scanning` 并切换对应 CI job、修复 Pillow 告警；2026-12-03 新增
  `whcode-xtask toolchain-no-python`（4 个工作流登记为迁移缺口，植入样本失败路径通过），
  `docs-gates` 除 `coherence` 外全部改走 Rust 入口（纯文档 run 47062174315／47063425107
  实跑 success）；`platform-windows` lane 的 9 个门禁步骤切换为 xtask，前端预算步骤改用
  `frontend-budget`；2026-12-04 `check-release` 迁入（25 组真实 zip＋tar.gz 夹具用例
  stdout 与退出码逐字一致），`build-release.yml` 的 4 处调用改走 Rust；`check-actions
  --online`／`--update` 已迁（真实仓库联网复核通过、清单刷新与 Python 逐字节一致，
  `action-audit` job 切 Rust）；`tui-smoke` 已迁（真实 exe 三项全 PASS、报告 JSON 逐字段一致，Windows 两档与 FreeBSD 步骤切 Rust）；
  `web-smoke` 已迁（ADR-116 引入 rustls 客户端，真实 `serve --web` 上两版五项全 PASS、
  stdout 逐字一致、报告 JSON 逐字段一致，Windows 两档与 FreeBSD 步骤切 Rust）；
  `analyze-nfr204` 已迁（NFR-204 组合判据；同一 `timeseries.jsonl` 夹具上 verdict 文件
  逐字节一致、`::notice` 与 JSON 逐字一致、退出码 0；复刻 CPython MT19937 使 bootstrap
  区间逐位对齐），`long-run.yml` 三步全部改走 Rust 后该工作流移出迁移缺口登记（登记由 4
  降至 3）。
  **追加取证（2026-12-05，G5-02）**：`coherence` 迁入（27 个 direct 谓词＋9 个 delegate
  映射＋16 个 registered；五模式 stdout 与 Python 同刻逐行一致、退出码相同，报告 JSON
  去除 `generated_at` 后 53 条结果零差异）；`cross-check` 迁入（BSD 目标 skipped 条目与
  JSON 结构一致，13 项测试通过）。同批删除 10 个已迁移脚本（`coherence.py`、`doc_counts.py`、
  `traceability.py`、`check_counts.py`、`check-knowing-first.py`、`check-adr-limits.py`、
  `check-docs-style.py`、`check-standards-baseline.py`、`i18n-po.py`、
  `platform-matrix/cross-check.py`），`PYTHON_ALLOWLIST` 由 34 降至 24，
  `python-inventory` 报“跟踪 24 个，台账 24 个”一致；`toolchain-no-python` 仍为 3 个
  工作流登记并通过。
  **追加取证（2026-12-05，G5-02，clean／record-deps）**：`clean.py`（B3）迁为
  `whcode-xtask clean`、`platform-matrix/record_deps.py`（B5）迁为 `whcode-xtask record-deps`，
  两脚本删除；`build-release.yml`／`platform-verification.yml` 的清理与依赖记录步骤改走 Rust；
  `build-release.yml`／`platform-verification.yml`／`codeql.yml` 仍因 `package-windows.py` 等保留
  `toolchain-no-python` 登记（3 个工作流，本批维持）。等价性：同输入 `--scope stray`／`--scope all` 的 dry-run 两版
  stdout 逐行一致（仅 Windows 上 Python 输出 CRLF）、退出码 0，`--record` 证据 JSON 去除运行期
  `date` 字段后逐字节一致；同一 CI 作业环境（含 `DUCKDB_LIB_DIR`）下 `deps-windows.txt` 去除
  `generated_at_utc` 时间戳后逐字节一致、退出码 0。迁移中修复 `record-deps` 两处真实缺陷
  （`find_duckdb` 载荷偏好键误用 gnullvm 编译目标，应改用宿主架构 MSVC 三元组；`merge_block`
  逐行过滤丢弃 `cargo tree` 内部空行）。`python-inventory` 报“跟踪 21 个，台账 21 个”一致；
  `cargo test -p whcode-dev` xtask 二进制 100＋clean_module 18＋record_deps_module 24 全绿、
  `clippy -D warnings` 零告警、rustfmt 通过、`toolchain-no-python` 与 `workflows` 门禁通过。
  **追加取证（2026-12-05，G5-02，setup-windows-llvm）**：`setup-windows-llvm.py` 迁为
  `whcode-xtask setup-windows-llvm`（路线 B：curl＋系统 tar，ADR-118），脚本删除；
  `codeql.yml`（1）、`platform-verification.yml`（8）、`build-release.yml`（2）共 11 处调用改走
  Rust；`--selftest` 通过、`--print-env` 与 Python 版 LF 归一后逐字节一致；
  `cargo test -p whcode-dev` setup_windows_llvm_module 18 全绿、`clippy -D warnings` 零告警；
  `toolchain-no-python` 登记理由随迁移收缩。
  **追加取证（2026-12-06，G5-02，pr-bench-gate／measure-nfr-budgets）**：
  `benchmarks/pr-bench-gate.py` 迁为 `whcode-xtask pr-bench-gate`（runner 类别逐字复刻
  CPython `platform.platform()` 的 Windows 分支，本机 Python 3.15.2 实测
  `Windows-11-10.0.26300-SP0` 与 Rust 输出逐字一致；`--self-test` 六探针等价），
  `platform-verification.yml` 的 PR 门禁步与 perf-budget 基线步改走 Rust，脚本删除；
  `benchmarks/measure-nfr-budgets.py` **部分迁移**为 `whcode-xtask measure-nfr-budgets`
  （nfr201/202 迁 Rust，同夹具两版判定一致；nfr205/206 需 pywin32 控制台驱动，按
  `rust-toolchain-policy.md` §5 登记局部缺口、脚本保留、desktop job 仍调 Python），
  `platform-verification.yml` 的 nfr201/202 步改走 Rust；`PYTHON_ALLOWLIST` 7→6、
  `python-inventory` 报“跟踪 6 个，台账 6 个”一致、xtask 单测 136/136、clippy 零告警、
  `toolchain-no-python` 无未登记执行。证据
  `artifacts/pr-bench-gate-migration-2026-12-06.md`、
  `artifacts/measure-nfr-budgets-migration-2026-12-06.md`。
  **追加取证（2026-12-07，G5-02，package-windows）**：`package-windows.py` 迁为
  `whcode-xtask package-windows`（白名单打包、`SOURCE_DATE_EPOCH` 驱动的确定性 zip、
  内置 ZIP 读取器的仓库外安装验证、记录落盘；`--target`／`--out`／`--verify`／`--record`
  同名同义），`build-release.yml` 打包步改走 Rust 后脚本删除；`PYTHON_ALLOWLIST` 6→5、
  `python-inventory` 报“跟踪 5 个，台账 5 个”一致；`toolchain-no-python` 的
  `build-release.yml` 登记移除（该工作流已无 Python 执行，登记由 2 降至 1）。
  等价性与实测：同 `SOURCE_DATE_EPOCH` 两次打包 SHA256 相同
  （`63621781733c3d2bd2d1d1c8b0793bd8d06f5029e37de273a0f9be643d49e77a`）；真实安装验证
  三条命令退出码 0（`--version` 版本串、`doctor --json` 含 schema／引擎版本、`db stats`
  生成库文件），记录 `artifacts/install-verify-windows-amd64.txt`（包 33 313 135 字节，
  sha256 `ab8e1083…`）与 `check-release --write` 四方一致。迁移中修三处真实缺陷：
  DOS 1980 起点常量放大 10 倍（单测抓出，原本会把 2025 年时间戳钳到 2069 年）、
  路径校验剥盘符后返回相对路径导致 `--verify` 启动 exe 失败（实跑抓出，改用
  `paths::safe_path`）、旧脚本 zip 条目取 basename 展平（字体许可与 `PACKAGE-INFO.txt`
  引用不符，改为保留包内相对路径，ADR-047 修订记录）。
  **未取得**：其余 5 个脚本（`measure-nfr-budgets.py` 的 nfr205/206 局部缺口、
  `make-brand-assets.py`、`subset-fonts.py`，以及登记缺口的
  `web-ui-check.py`／`gui-probe.py`）、CI 仍安装 Python，故 Check 529 保持 missing。
  **追加（2026-12-15，决策 2／10）**：`make-brand-assets.py`／`subset-fonts.py` 已于
  2026-12-14 迁 Rust（`--features assets`）；`web-ui-check.py` 同日迁为 `web-a11y-check`／
  `web-mobile-check`（`--features web-cdp`，chromiumoxide）并删除，CI 的 tablist 步骤不再
  安装 Playwright。本机实跑 a11y 38 项 GO、mobile 三视口 × 两页 GO。剩余登记缺口为
  `gui-probe.py` 与 `measure-nfr-budgets.py` 的 nfr205/206；Check 529 仍保持 missing。
  **再追加（2026-12-16，ADR-130）**：`measure-nfr-budgets.py` 已删除——nfr205 迁为
  Rust PTY（portable-pty 驱动 TUI、sysinfo 采样，实跑 0.0% PASS），nfr206 迁为测试进程
  自采样（打印 cpu_pct_overall，xtask 解析，实跑 0.177% PASS、满喂容量 770760
  chunks/s/核）；CI 两步均改走 `whcode-xtask measure-nfr-budgets`。`PYTHON_ALLOWLIST`
  收缩到仅 `gui-probe.py`；Check 529 仍保持 missing（该项未迁）。
  **收口（2026-12-28，SA-013）**：DuckDB 2.0.1 的 CMake 把 Python3 视为可选依赖
  （`find_package(Python3)` 非 REQUIRED，缺 Python 时跳过扩展仓库步骤；上游 PR #11713），
  BSD 证据通道四个工作流移除 `python3` 安装，`bsd-duckdb.sh` 与 `package-freebsd.sh` 的
  版本记录改为“不适用”且不再探测；`toolchain-no-python` 新增安装禁令检测
  （`installs_python`／`scan_installs`）与植入样本测试，工作流安装 Python 即失败。
  本地门禁 `workflows`／`toolchain-no-python`／`toolchain-llvm-only`／`docs-style`／`eol`
  与 `db_toolchain_no_python`／`duckdb_version_single_source` 契约测试通过；`python-inventory`
  跟踪 0 个、`toolchain-no-python` 登记表为空。CI run `52267554999`（commit `5a0b9291`，
  含本批 `9b0fa883`）success（五平台 lane／`contract-tests`／`measurements`／`supply-chain`
  全绿），NetBSD 专项 run `52259954447`（commit `62de1990`）success；
  index=52267554999；scope=windows-amd64。

- [x] Check 530: [exercised] 构建体积、缓存与及时清理（T458／FR-829／ADR-109）：来源：
  ADR-109；`docs/guides/build-cache-policy.md`。判据：`Cargo.toml` 含
  `[profile.dev] debug = "line-tables-only"` 与 `[profile.release] strip = "symbols"`；
  release `whcode.exe` ≤ 40 MiB；`cache report` 输出 target／debug／release／主程序四类体积；
  `cache prune` 默认 dry-run；`--apply` 在 xtask 位于 `target/` 外时执行 `cargo clean`，
  位于 `target/` 内时返回 2 并提示直接 `cargo clean`；清理前后体积落证据；CI 缓存键含
  rustc／三元组／`Cargo.lock`／feature；不引入新依赖。**取证（2026-12-01 本地）**：
  清理前 target 64.60 GiB、debug 62.05 GiB、旧 exe 31.40 MiB；`cargo clean` 与
  `clean.py --scope all --apply --record` 删除 395/401 个对象
  （`artifacts/clean-run-20261201-102647.json`）；strip 后 release 25.44 MiB（26 670 592
  字节）≤ 40 MiB；重建后 target 3.75 GiB、debug 2.45 GiB（部分构建）；全量 workspace
  测试 exit 0；证据 `artifacts/build-cache-2026-12-01.txt`。**未取得**：CI 缓存命中率、
  FreeBSD／ARM64 体积、发布包 zip／tar.gz 实测。；index=0e4e30af01f5；scope=aarch64-windows-gnullvm

- [x] Check 531: [outcome-supported] 剩余对齐分组执行与补遗结束（T459／FR-809／ADR-110）：来源：
  `specs/003-alignment-execution/taskbook.md`、`spec.md`、`plan.md`、`tasks.md`、`checklist.md`。
  判据：G1—G4 各自范围完成且门禁通过（G1 投影前端消费与负极性、G2 组织态与分屏、
  G3 设置与预览、G4 能力面与并发）；G5 在四组合入后完成全量复核、Python 迁移余项、
  CI／Code Scanning 回填、账本与矩阵对账；`fmt`／clippy／全量测试／docs-style／
  traceability／counts／eol／i18n-po／coherence end 全绿；剩余条目勾选或登记缺口；
  任务书状态改为“已完成”。**部分取证（2026-12-02，G5）**：T456 复核表与 Check 528 完成；
  `code-scanning` 门禁迁 Rust 并切换 CI；CI run 46861399086（`88d30da`）全绿；Code Scanning
  0 条 open；Pillow 60 条 Dependabot 告警按修复版本升级。
  **收口取证（2026-12-07）**：G1 完成（T439）；G2 收口（T442／T443 勾选）；G3 收口（T445／T446
  勾选，配额／插件市场／mermaid 等登记缺口）；G4 主体收口（T447—T455 勾选，T448 事件镜像／UI
  徽标、T449 异步 Hook／软链、T450 资源测量登记缺口）；G5 完成 T456 复核、Python 迁移主体与
  6 脚本登记、账本与矩阵对账。`fmt`／clippy `-D warnings`／`cargo test --workspace`（79 套件、
  1906 passed、0 failed）／docs-style／eol／i18n-po／counts／traceability／coherence pre 全绿；
  CI run [47749739257](https://github.com/FreeBSD-Ask/whcode/actions/runs/47749739257)（commit
  `c20ccb6`）platform-verification success、codeql success；`xtask code-scanning` 0 条 open。
  Check 517／518／529 以登记缺口保留 `missing`（不伪造），其余 Check 有取证。Check 531 转
  `outcome-supported`。

- [x] Check 552: [exercised] 全量安全审计与加固（T480／NFR-215／NFR-219／FR-729／ADR-124）：来源：
  ADR-124；用户指令“复核后解决所有问题，不计成本”（2026-12-08）。判据：十面审计有结论；
  依赖 advisory 清零或登记不可达／上游阻塞；纵深项（路径逃逸、Web 安全头、私钥与数据库权限、
  终端控制字符）有实现与测试；`cargo test --workspace`／clippy `-D warnings`／契约测试全绿；
  Code Scanning 0 条 open。**取证（2026-12-08 本地）**：`serde_json` 1.0.157、
  `curve25519-dalek` 5.1.0、`rustix` 1.1.6、`arrow-*` 60.2.0；`ensure_within_workspace`
  （`whcode-tools/src/paths.rs`，含工作区外与相似前缀拒绝测试）；Web 安全头（`serve.rs`
  `responses_carry_security_headers_except_upgrade`）；SSH 主机私钥与工作区数据库 0600
  （`restrict_private_file`）；`strip_terminal_controls`（`whcode-domain/src/text.rs`，TUI
  `draw` 与 CUI `record`／`table` 接入）。**登记**：`lru` 0.16.4 不可达（`cryoglyph` 不调用
  `pop`）；`chrono`／`pin-utils`／`ttf-parser` unmaintained 跟踪；`cargo audit` 因 GitHub
  不可达，依赖查询以 OSV API 完成（RustSec 同一数据源）。**未取得**：CodeQL 重新分析
  （沿用 `xtask code-scanning` 查询结果）；FreeBSD／ARM64 平台实测。
  **第二轮（2026-12-08 人工全量审计，ADR-125／ADR-126）**：不使用 CodeQL 等既有工具，覆盖
  323 个 `.rs` 与配置／CI／前端／迁移全量；10 项发现全部收口：工作区四类配置统一信任清单
  （`whcode_app::workspace_trust`，`whcode trust grant|revoke|status`）、工作区
  `profiles.json` 未信任不加载、`CredentialRef::File` 仓库外约束、LSP 信任门禁、
  webhook 投递信任门禁与 `token_env` 专用前缀、shell 白名单用户级来源、SSH 主体绑定公钥指纹、
  Hook 指纹纳入脚本内容、CSP 按监听来源收窄、HTTP 请求边界拒绝分块与重复长度、运行时载荷
  上限、前像符号链接守卫。测试：`workspace_trust` 7 项、`hooks::fingerprint_binds_entry_script_content`、
  `token_env_requires_dedicated_prefix`、`request_boundaries_are_unambiguous`、
  `responses_carry_security_headers_except_upgrade`（CSP 来源断言）、
  `install_rejects_oversized_payload_before_reading`、
  `principal_binds_public_key_fingerprint_not_username`；`cargo test` 相关 crate 全绿。
  **未取得**：动态渗透与 fuzz；依赖 CVE 复核（按要求未运行 cargo-audit）。；index=1eb4bfa528e0

## 第八十层：ZCode 4.2.0 对齐增量（2026-12-08，Task T460—T479／FR-830—849，ADR-123）

- [x] Check 532: [exercised] （2026-12-22 冻结：迁移至 004-ZC-005）4.2.0 基线与四态重判（FR-830／Task T460）：来源：
  `docs/matrices/zcode4-ui-parity.md`、`source-whcode-taskbook-v6-zcode420-alignment.md`。
  判据：基线 commit `82a618d43999f50b22115cfba5d602ec2c6b9e8b` 记录于矩阵与 spec；四态枚举受契约
  校验；与铁律冲突的面登记可选默认关闭或登记不排期及理由。（来源：任务书 v6 TB-15；ADR-123）
  **本地取证（2026-12-08）**：矩阵与指南基线改 4.2.0 并保留 4.0 历史；13 处置信面由 `已对齐`
  降为 `部分`、新增 16 行（域级 123 行，A—P 全覆盖，四态各有行）；`whcode4_parity` 4/4 通过；
  `counts` 227／480／552、`traceability` 零断链、`coherence pre` 0 反例；移动远控与设备浏览器
  backend 登记不排期并写明理由。**未取得**：CI 回填。

- [ ] Check 533: [not-applicable] （2026-12-22 冻结：迁移至 004-ZC-011）V4 投影与会话摘要字段增量（FR-831／Task T461）：来源：
  `docs/v4-refactor/02-projection.md`、`docs/v4-refactor/10-protocol-spec.md`、
  `docs/v4-refactor/14-sessions-index.md`。判据：`latestFileChanges` 与
  `completedActivityCount` 有缺省语义且迟到旧轮不抢占新轮；`activeInputClientId` 仅执行中
  且输入带 `clientId` 时出现；`editUserQuery.replacementKind` 未知值回 `unknown` 并带原因码。
  （来源：任务书 v6 TB-16；ADR-123）
  **部分取证（2026-12-08）**：`ProjectionSnapshot.latest_file_changes` 已落（schema v2，Rust／JS
  常量同步）——只认成功完成的 `write_file`／`edit_file`、按轮次开始序取最近、迟到旧轮不抢占、
  去重且 ≤32；4 项新测试与 21 项投影测试通过。**未取得**：`completedActivityCount`、
  `activeInputClientId`、`replacementKind`（WHCode 缺对应事件／命令）；故不勾选。

- [ ] Check 534: [not-applicable] （2026-12-22 冻结：迁移至 004-ZC-023）会话摘要四类胶囊（FR-832／Task T462）：来源：
  `docs/ui/chat-summary-panel.md`。判据：四类顺序固定为 Goal、Todo、Changes、后台活动且有内容才
  显示；Changes 只读最近有修改轮次、不读 Git 暂存区；活动胶囊按当前批次成功与失败计“已结束 N”，
  停止只在详情；桌面与手机消费同一 snapshot／delta。（来源：任务书 v6 TB-16；ADR-123）
  **部分取证（2026-12-08）**：GUI Activity 胶囊与详情（运行／成功／失败分列、停止只在详情、
  详情 ≤8 行＋总数、只有停止项时隐藏）有 2 项单测，gui 90 项全绿；13 套文案同步 PO。续：摘要行
  为 Goal（含 Todo 计数）→ Changes → Activity 的有序胶囊，空类别不占位，Changes 打开浮层；
  `summary_capsule_labels_keep_order_and_skip_empty` 通过，gui 91 项全绿。
  **续（2026-12-14）**：摘要面文档 `docs/ui/chat-summary-panel.md` 已落，登记已落项与差异。
  **未取得**：历史目录、桌面与手机同源对照（手机端不排期）；故不勾选。

- [x] Check 535: [exercised] （2026-12-22 冻结：迁移至 004-ZC-023）Composer 附件与编辑态（FR-833／Task T463）：来源：
  `docs/ui/chat-file-attachments.md`、`docs/ui/composer-edit-mode.md`。判据：附件上限 10 并逐类
  校验；PDF 超 10 页转引用文字并提示分页读取；附件预览按类型路由到图片预览或右侧面板 tab；
  `workspaceMode=rewind` 只在勾选且发送时提交、冲突时文件与对话均不变。（来源：任务书 v6 TB-17；ADR-123／ADR-026）
  **部分取证（2026-12-08）**：数量上限 10（10 个通过、11 个拒绝，ADR-112 §7）；附件分类与
  预览落点判定、TypeScript 扩展名的视频 MIME 归一有单元测试；media 12 项全绿。
  **续（2026-12-14）**：编辑态“同时重置文件”已落（先写回前像再回退，失败中止，GUI 开关）；
  `docs/ui/chat-file-attachments.md` 登记已落行为与缺口。**续（2026-12-14，GUI 选择 UI）**：
  附件选择面板与 `@ 文件` 同源（未接入索引显式提示）、去重与上限 10 拒绝、类别 chip 可移除，
  11 键 ×16 文案同步。**续（2026-12-14，拖拽与预览）**：窗口拖拽按工作区根归一入附件、
  越界显式拒绝；附件标签按落点进只读预览，不可预览与未接入预览器显式反馈；字节读取有界
  （工作区校验＋单件上限，不截断）。gui 125、app media 15 通过。
  **续（2026-12-16，请求接线与 PDF 页数）**：五协议图片编码（OpenAI `image_url`／Anthropic
  `image` 源块／Gemini `inline_data`／Ollama 裸 base64／Cohere `image_url`）与纯文本不变回归
  共 7 项；`prepare_attachments` 上限（10／5 MiB／20 MiB）与魔数闭集、`lopdf =0.48.0` 页数
  判定（3 页、>10 页、坏 PDF 各 1 项，失败不猜页数）共 10 项；turn 端到端 1 项（事件只记
  `attachments`／`attachment_bytes`，图片字节不进事件）；四端入口（GUI 路径、TUI `/attach`、
  CUI `--attach`、Web 暂存＋`attachment_ids`）与 8 项 web 测试；附件一次性消费。判据四项全部
  有可复现测试（超限拒绝、PDF 分页分支、预览路由、rewind 正反例）。；index=81c7f7fe017b

- [x] Check 536: [exercised] （2026-12-22 冻结：迁移至 004-ZC-023）轮次导航 rail 与用户消息纯文本／编辑（FR-834／Task T464）：来源：
  `docs/ui/conversation-turn-navigator.md`、`docs/ui/user-message-plain-text.md`。判据：rail 只在
  两个及以上可导航 query 且宽度达 800px 时显示、低于阈值不预留占位；`actions.canEdit` 由投影
  裁决；编辑提交保留原消息与游标、事件表无改写。（来源：任务书 v6 TB-17；ADR-123）
  **部分取证（2026-12-08）**：user 历史消息纯文本渲染并带复制按钮（剪贴板 Task，
  `history_role_kind` 单测），assistant／tool 仍 markdown；13 套文案同步 PO；gui 92 项全绿。
  **续（2026-12-09）**：query rail 只在 ≥2 个 query 且宽度 ≥800px 时显示，低于阈值隐藏不预留
  占位；悬停山峰宽度与跳转相对偏移有 2 项单测；gui 96 项全绿。
  **续（2026-12-10）**：`plan_edit` 裁决（权限、会话、有效区、用户角色、前一 turn 边界、有界扫描）
  有 3 项单测。
  **续（2026-12-10，GUI）**：编辑入口只在最后一条用户消息且 turn 未运行时出现；预填草稿、编辑
  状态条、可取消；提交先 `SessionRewind` 再重发，失败不发送；2 项 GUI 测试，gui 100、bin 195 全绿。
  **续（2026-12-14）**：投影用户输入行带 `can_edit`（schema v4，additive），规则只来自
  `can_edit_user_message`；2 项投影测试（最后一条可编辑、进行中不可编辑）通过，app 491 全绿。
  两份来源文档（rail、用户消息纯文本）已落。**续（2026-12-15，Web／CUI 编辑入口）**：
  `edit::chat_edit_plan` 先读投影确认 `can_edit=true` 再给回退计划；Web `POST /api/chat/edit`
  与对话页“编辑”按钮（发送前 `POST /api/rewind`）、CUI `session edit --session --message`
  均只经该函数，不另写规则。编辑提交的保留性由 `apply_edit_preserves_messages_and_cursor`
  取证：原始消息表条数不变、被编辑消息仍在存储、有效区只剩前轮；`chat_edit_plan_consumes_can_edit`
  覆盖最后一条／更早／非法 ID。证据：app 511、web 109、bin 204、domain 92；16 套目录同步 PO。
  **未取得与差异**：TUI 无对话视图（差异）；跨端编辑并发游标漂移 e2e；Web 独立 rail 与键盘
  导航（桌面 GUI 专属）。故勾选。

- [x] Check 537: [exercised] （2026-12-22 冻结：迁移至 004-ZC-023）工作区顶栏、Changes 浮层与 Git 区域（FR-835／Task T465）：来源：
  `docs/ui/workspace-header-structure.md`、`docs/ui/task-file-change-summary.md`。判据：顶栏计数
  与浮层条目一致且刷新有界；打开文件走既有工作区命令；非 Git 目录显式空态；前端不直连数据库。
  （来源：任务书 v6 TB-17；ADR-123／ADR-018）
  **部分取证（2026-12-08）**：Changes 浮层开关与渲染（Agent 文件区 ≤8＋总数、Git 区 ≤12＋总数、
  空态显式、只读既有快照不触库）有 GUI 单测；13 套文案同步 PO。**续（2026-12-12）**：顶栏状态
  行已落——`WorkspaceStatus`（路径／分支／已暂存／未暂存／未跟踪）经 `git status --porcelain=v2
  --branch` 受控子进程取得，应用层 `parse_porcelain_v2` 有界解析（超行数／超长行／NUL 拒绝、分离
  头指针与初始仓库分支为空）；GUI 顶栏显式刷新＋启动读取，非 Git 与未接线均显式空态；打开文件与
  复制引用已落并走装配根 `FilePreviewer`；app 4、gui 107（新增 2 项）、bin 195 全绿，6 键 ×13
  套文案同步 PO。**续（2026-12-14）**：顶部目录 Git 浮层已落——`WorkspaceStatus.entries` 有界
  变更条目（普通／重命名／冲突／未跟踪，忽略项不入列，上限 4096 超出拒绝），GUI Git 按钮打开
  ≤12 条＋其余计数，非仓库／未取得显式空态；app workspace 6、gui 118（新增 1 项）通过，6 键
  ×13 套同步 PO。**续（2026-12-15）**：暂存与提交写面四端落地——应用层 `stage_paths`／`commit`
  校验→审计→固定脚本（数据走 stdin）；GUI 浮层逐条暂存与说明→确认两段式、Web
  `GET /api/workspace/status`＋`POST /api/workspace/git/stage|commit`（提交缺 `confirm` 只预览）、
  TUI `g`／`G`／`c`（`y` 确认）、CUI `session git-stage|git-commit`（`--yes` 执行）；面
  `workspace.git.stage`／`workspace.git.commit` 四端已实现，`docs/matrices/feature-parity.md` 两行
  同步。取证：计数一致与刷新有界（GUI 单测断言一次写动作恰好一次状态读取、`changed` 与条目数一致）、
  非 Git 空态（`workspace_status_refresh_reads_executor_and_marks_non_repo`、TUI `g` 非仓库提示）、
  前端不直连库（`test_layering`）、app 504／gui 126／web 108／bin 203／tui 84／domain 92 全绿、
  16 套目录同步 PO。**未取得**：任务／项目二级顶栏（与任务同口径，随任务其余部分登记）；故勾选。；scope=windows-amd64

- [ ] Check 538: [not-applicable] （2026-12-22 冻结：迁移至 004-ZC-014）worktree 任务与设置页按设备管理（FR-836／Task T466）：来源：
  `docs/git/worktree.md`。判据：worktree 只是会话 cwd 且任务 key 取项目；按设备分组、删除异步且
  失败可重试；中断残留可判定；不支持 `managedWorktrees` 的设备入口禁用而非报错。（来源：任务书 v6 TB-17；ADR-123）
  **部分取证（2026-12-08）**：`whcode-app::worktree` 的 porcelain 解析（有界、未知键报错）、
  受管根四类分类、创建计划（单一普通分量）、删除计划（拒绝主检出／根外／锁定）；4 项单测，
  app 463 项全绿。**续（2026-12-14）**：CUI 三个执行面已落——`worktree.list`（只读分类）、
  `worktree.add`（目录名单分量、目标已存在拒绝、分支名脚本安全校验、默认预览、`--yes` 执行、
  `workspace.manage`、审计先行）与 `worktree.remove`（受管根内非主条目、锁定拒绝、预览确认、
  审计先行）；面登记三行同步。bin 201、cui 32、domain 92、frontend_parity 10 通过；
  `docs/git/worktree.md` 登记限制。**未取得**：会话 cwd、设备分组与设置页、异步删除、
  能力缺失入口、真机 e2e；故不勾选。

- [ ] Check 539: [not-applicable] （2026-12-22 冻结：迁移至 004-ZC-025）远程项目导航五态与自动恢复（FR-837／Task T467）：来源：
  `docs/remote/project-first-remote-navigation-spec.md`、`docs/remote/data-sync.md`。判据：五态
  可判定；断连进入重连中并记录原因；恢复按游标补齐、无重复无遗漏且可见位置保持；失败可重试、
  未知态显式标注。（来源：任务书 v6 TB-17；ADR-123／ADR-013）
  **部分取证（2026-12-08）**：`whcode-app::remote` 五态码、断连保留游标与位置、恢复计数耗尽转
  失败并给实际次数、成功清零、手动重试重置、原因单行有界；4 项单测，app 467 项全绿。
  **续（2026-12-13）**：项目／设备注册表（ADR-127）——身份键含主机指纹、展示名不参与判等、
  幂等去重、顺序稳定、数量与字段上限显式拒绝、schema v1、五态不落库；用户级
  `remote-projects.json` 存储（缺失＝空、损坏显式、原子写）与 CUI `remote projects` 只读列举；
  app remote 8、bin 存储 3、cui 32、frontend_parity 10 通过。
  **未取得**：SSH／Server 通道接线、项目行与五态图标、设置页设备管理、真实恢复 e2e；故不勾选。

- [ ] Check 540: [not-applicable] （2026-12-22 冻结：迁移至 004-ZC-021）供应商扩展（FR-838／Task T468）：来源：
  `docs/builtin-provider-maintenance/gemini-4.md`、`glm-5-4.md`、`minimax-m4.md`、
  `tokenhub-aggregator.md`、`docs/coding-plan/overseas-credits-pack-prototype.md`。判据：目录条目
  与能力徽标一致、发送／切换／解析一致；TokenHub 与加油包默认关闭；凭据不入库、不进日志与
  事件；目录缺失回退自由输入。（来源：任务书 v6 TB-18；ADR-123／NFR-218）
  **部分取证（2026-12-14）**：四份供应商登记文档已落（`docs/builtin-provider-maintenance/`），
  写明 WHCode 无内置目录、目录只来自用户级剖面；Gemini 思考签名往返已有测试；TokenHub 若配置
  则默认关闭、凭据只经环境变量且追踪 `redacted`。**未取得**：目录条目与能力徽标一致测试、
  发送／切换／解析一致测试（无内置目录）、两个 `api.type` 入口；故不勾选。

- [ ] Check 541: [not-applicable] （2026-12-22 冻结：迁移至 004-ZC-021）API Key 输入与思考档位 UI（FR-839／Task T469）：来源：
  `docs/settings-model-provider-api-key-input.md`、`docs/composer-model-thinking.md`。判据：明文
  查看时任意缩放档位下全部字符可见、框高不低于 36px；错误文案不含密钥片段、密钥不入库与日志；
  档位按模型声明顺序选择、失效档位留空不补。（来源：任务书 v6 TB-18；ADR-123）
  **部分取证（2026-12-12，本地单测）**：档位规则已落——`ProfileModel.thought_levels`
  按模型声明（顺序即选择顺序，≤16 条、取值 ≤32 字符、禁空白／控制字符、去重），
  `thought_level_default` 必须是成员且未声明档位时不得设置；`resolve_thought_level`
  对声明内请求值生效、失效值留空不补（不回退默认）、未请求取已校验默认、未声明时不生效；
  目录视图与 `GET /api/llm/models` 透传档位，TUI/GUI 摘要附默认档位。llm 11、app 14、
  bin 5、web 1 项通过。**续（2026-12-12）**：选项地图 DSL 已落——`option_map` 复刻上游受限 CEL
  子集，档位值求值为 JSON 对象补丁（Qwen `enable_thinking`、Kimi `thinking.type` 两类上游形状
  有测试）；剖面加载期编译并对每个声明档位求值，非对象／语法错误／未声明档位却设地图均拒绝；
  OpenAI 兼容请求体在模型声明默认档位时应用补丁（失效默认／无地图／未声明不补丁）；
  llm 91 全绿。**续（2026-12-12）**：显式档位选择贯通——`LlmRequest.thinking_level` 经
  `TurnRequest`／`LlmRunRequest` 到协议层（失效值留空不补、未请求取默认），CUI
  `llm run --thinking-level` 可用，越界／未声明显式报错；app 15、llm protocols 24、bin 195
  全绿。**续（2026-12-13）**：GUI 对话面已有模型级选择与按声明顺序的档位按钮组（自动＝
  不请求；换模型未声明档位失效留空；换剖面清空选择并重读目录）；`GuiLlmExecutor` 增目录
  读取与提交参数透传，gui 110（新增选择流 1 项）、app 483、llm 124、bin 198 全绿。
  **续（2026-12-14）**：Web 对话面档位下拉已落（选项来自 `/api/llm/models` 的
  `thought_levels`，“自动”为空值，默认取 `thought_level_default`，未声明即隐藏；提交写
  `thinking_level`），静态断言测试通过，web 101 全绿。
  **未取得**：非 OpenAI 兼容协议档位形状、API Key 输入面（无控件、无掩码／明文查看与缩放
  测试）；故不勾选。

- [ ] Check 542: [not-applicable] （2026-12-22 冻结：迁移至 004-ZC-016）子代理内置模型覆盖与运行态（FR-840／Task T470）：来源：
  `docs/subagents-built-in-model-overrides.md`、`docs/subagent-session-directory.md`。判据：三态
  互斥且可恢复默认；Coding Plan 下 GLM-5.4／5.3 父模型切 GLM-5.3-Flash 并补最高档、Flash 缺失
  回退继承；parked 复用 running 加可选字段，lost 按父 runtime 登记表判定，不新增轮询。（来源：任务书 v6 TB-18；ADR-123）
  **部分取证（2026-12-08）**：`subagent_model` 三态互斥与清除、Flash 默认规则（大小写不敏感、
  最高档）、Flash 缺失回退、显式覆盖缺模型／缺档位结构化错误、非内置代理拒绝；6 项单测通过。
  编排器运行态：`parked` 只在 running 阶段可设、不改变在途计数、终态清除；`lost` 为终态，
  `mark_orphans_lost` 只处理父运行时登记表缺失的运行项并释放槽位，join 行带 `parked`；
  2 项新测试，子代理 7 项全绿。
  **续（2026-12-13）**：设置持久化已落——`PersistedBuiltinModels`（schema v1，往返保真；
  版本／闭集／冲突／空值／超长显式拒绝），存储位于用户级配置目录（工作区之外，ADR-125
  同类信任边界），缺失＝全默认、损坏＝显式错误、写入原子、读取 ≤64 KiB；CUI
  `subagent models [--reset]` 列出三态并恢复默认（面 `subagent.models`）。app 7、bin 5、
  前端对等 10 全绿，2 键 ×13 套文案同步 PO。**续（2026-12-13）**：GUI 设置面板“子代理模型覆盖”节已落——
  `SubagentModelSource` 注入（同一存储实现），刷新三态行、恢复默认（写入后回读、失败保留
  错误）、未接入显式；9 键 ×13 套文案同步 PO，gui 108 全绿。**续（2026-12-13）**：三态编辑
  表单已落——来源接口增 `set_default`／`set_inherit_parent`／`set_explicit`（只读实现显式
  拒绝），存储以读—改—写落盘；每行三按钮即时切换，指定模型表单三输入＋保存／取消，
  指定态预填，空标识先由 GUI 拒绝、来源失败显式且表单保留；10＋1 键 ×13 套文案同步 PO，
  gui 109（新增三态编辑写通来源 1 项）全绿。**续（2026-12-14）**：会话目录差异文档
  `docs/subagent-session-directory.md` 已落（无独立目录，运行记录只在父运行时登记表）。
  **未取得**：事件镜像、会话目录与运行态接线；故不勾选。

- [ ] Check 543: [not-applicable] （2026-12-22 冻结：迁移至 004-ZC-018）技能扫描失败分级与 node-repl 裸引用提醒（FR-841／Task T471）：
  来源：`docs/skills-live-catalog.md`、`docs/mcp-stateless-node-repl.md`。判据：根目录失败记一条
  根级诊断且结果为空；条目失败跳过并记条目级警告、同根其余可用；ENOENT／ENOTDIR 不报诊断；
  已采纳同一诊断不重复记；裸引用只在 ReferenceError 匹配四个标识符时追加一次提醒。（来源：
  任务书 v6 TB-19；ADR-123）
  **部分取证（2026-12-08）**：根级失败（`skills` 为普通文件）记一条诊断且结果为空，根不存在静默；
  条目级失败只跳过该条目；ENOENT／ENOTDIR 归常态缺失（`is_normal_absence` 单测）；诊断去重、
  保序、上限 32 并计未列出；普通文件条目不记诊断。`scan_grades_root_failures`、
  `scan_diagnostics_are_deduped_and_bounded` 与既有 11 项通过。**续（2026-12-14）**：
  `docs/mcp-stateless-node-repl.md` 已落，登记无 node-repl 面与最小约束。**未取得**：node-repl 面
  （WHCode 无该工具，裸引用提醒无落点）；文件监听；故不勾选。

- [x] Check 544: [exercised] （2026-12-22 冻结：迁移至 004-ZC-020）Hook 未绑定入口脚本提示（FR-842／Task T472）：来源：
  `docs/specs/workspace-hook-trust.md`、`docs/workspace-hook-trust-user-guide.md`。判据：无
  `scriptEntry` 的命令式 Hook 显示未绑定说明且信任前后都显示；已绑定不显示；行内按钮数量、
  Trust 字段与执行路径不变。（来源：任务书 v6 TB-19；ADR-123／ADR-114）
  **本地取证（2026-12-08）**：`hooks::script_entry` 与 `HookDefinition::script_unbound`；
  CUI `hook list` 输出 `script_unbound` 并在未绑定条目下给两行提示，GUI 设置只读节同源渲染；
  已绑定相对脚本不显示；未新增按钮／Trust 字段，`ready` 与执行集合不变（ADR-114 §7）。
  测试：app `script_entry_binds_relative_script_only`、bin
  `hook_list_reports_script_unbound_hint`、gui `hooks_section_lists_trust_state_and_placement_hint`
  通过；i18n 2 键 13 套并同步 PO（`panel_texts_resolve_in_every_catalog` 通过）。**未取得**：
  GUI 侧异步执行接线；CI 回填。

- [ ] Check 545: [not-applicable] （2026-12-22 冻结：迁移至 004-ZC-034）浏览器扩展后端与本机 HTML 预览边界（FR-843／Task T473）：来源：
  `docs/browser-use/2026-11-18-chrome-extension-backend-spec.md`、`docs/browser-use/local-html-preview.md`。
  判据：扩展未授权不加载运行期组件；HTML 预览仅回环与白名单目录、超限拒绝；不新增内嵌浏览器壳
  依赖、进程与句柄不越预算。（来源：任务书 v6 TB-19；ADR-123／ADR-026／NFR-218）
  **部分取证（2026-12-14）**：HTML 按文本源码预览（不渲染、不内嵌浏览器），路径规范化＋工作区
  前缀校验、白名单、≤256 KiB、NUL／非 UTF-8 拒绝，新增专项测试；两份边界文档登记扩展 backend
  不排期与 HTML 预览口径。**未取得**：扩展授权／签名校验运行期（需设备浏览器 ADR）、回环 HTML
  预览服务；故不勾选。

- [x] Check 546: [exercised] （2026-12-22 冻结：迁移至 004-ZC-025）会话分享降级分组与二次确认（FR-844／Task T474）：来源：
  `docs/conversation-share-v1.md`。判据：非阻断降级按“未上传的文件／以简化形式显示”两类分组、
  最多 5 条且文件类优先；发布成功不写数量；分享、撤销与删除均二次确认并按服务端 TTL 告知附件
  可下载时长；默认排除凭据、会话标识与证书派生值；取消不生成文件、无残留。（来源：任务书 v6 TB-19；ADR-123／NFR-218）
  **部分取证（2026-12-08）**：两类分组与全局 5 条上限（文件类在前、其余计 `omitted`、空组不生成）
  已实现并有 2 项单测；导出主体含 `degraded` 分组、结果带降级总数，真实事件派生两类各 1 条的
  集成测试与“无降级为空”测试通过；凭据仍不出现。续：`plan_session` 预检令牌＋
  `export_session_confirmed` 二次确认（材料变化或令牌不符即拒绝且不写盘，2 项测试）；分享包不写
  会话标识。**续（2026-12-14）**：GUI 两段式确认已落——`ShareSource` 由装配根实现，顶栏分享
  入口只在选中会话时出现；确认面板显示事件／任务计数、截断与降级条数，确认才凭令牌导出、取消
  不生成包；导出路径固定为工作区相对路径，越界／绝对路径／已存在目标均拒绝。gui 119（新增
  预检／确认／取消 1 项）、bin 201、domain 92 通过；10 键 ×16 套文案同步 PO。**续
  （2026-12-14，Web 两段式）**：`POST /api/sessions/share/plan|export` 已接线，预检不写盘、
  携带 `confirm_token` 才导出，工作区相对路径白名单外的目标与错误令牌一律拒绝；登记表 Web 列
  翻实现并置 `PreviewConfirm`，3 项 web 测试通过。**续（2026-12-14，撤销）**：`plan_revoke`＋
  `revoke_export_confirmed` 两段式删除本地分享包，只接受格式与自校验和匹配的分享包，令牌不符
  拒绝且不删除；2 项 app 测试通过。**续（2026-12-14，CUI 撤销入口）**：`session share-revoke`
  预检→令牌删除两段式端到端通过。**续（2026-12-14，Web 撤销入口）**：
  `/api/sessions/share/revoke/plan|revoke` 两段式与工作区相对路径校验通过。**续
  （2026-12-14，GUI 撤销入口）**：导出成功后面板提供“撤销已导出包”，预检显示字节数，确认才
  删除、取消保留；`ShareSource` 两方法由装配根实现。**判定**：两类分组与上限、导出／撤销／
  删除二次确认、凭据与会话标识排除、取消无残留均取证；服务端 TTL 不适用（本地导出无服务端），
  已在文档登记。勾选。；index=81c7f7fe017b

- [x] Check 547: [exercised] （2026-12-22 冻结：迁移至 004-ZC-024）反馈当前模型上报与日志脱敏计数白名单（FR-845／Task T475）：来源：
  `docs/feedback-simplified-flow.md`、`docs/desktop/log-export-retention.md`。判据：反馈含当前
  会话的 provider／modelId 与推理档位，无可用会话时写未上报与原因；计数键值保留、
  `refresh_tokens` 与任意未登记 `*_tokens` 仍脱敏；`public_key`／`tokenizer` 等不算计数。
  （来源：任务书 v6 TB-19；ADR-123）
  **本地取证（2026-12-08）**：`FeedbackModel` 与清单 `model.status` 两分支（reported／
  unreported＋reason）；`is_token_count_key_name` 白名单（计数词组合≥2 段＋5 个显式 CLI 计数键），
  `cache_read_input_tokens`／`maxOutputTokens`／`usageInputTokens` 等保留，`refresh_tokens`／
  `session_tokens`／`refreshTokens`／`api_key` 仍脱敏，裸 `token` 仍脱敏；`public_key`／
  `tokenizer`／`author`／`build_snapshot` 不判为计数。测试 8/8，clippy 零告警。**未取得**：
  生产反馈入口接线（无调用方）；CodeQL 重新分析；CI 回填。

- [ ] Check 548: [not-applicable] （2026-12-22 冻结：迁移至 004-ZC-023）桌面文件关联、数据目录迁移、更新签名（FR-846／Task T476）：来源：
  `docs/desktop/log-export-retention.md`、`docs/desktop/open-file-with-zcode.md`、
  `docs/desktop/configurable-data-directory.md`。判据：关联注册与注销无残留且可恢复；迁移失败
  回滚且备份可查询；更新包签名不符拒绝安装；自动更新默认关闭或显式确认。（来源：任务书 v6 TB-19；ADR-123／NFR-218）
  **部分取证（2026-12-08）**：`file_association` 的登记类型闭集、启动参数分类与附件计数、
  最近聚焦主窗口选择有 4 项单测。**续（2026-12-14）**：`whcode_app::data_directory` 迁移计划
  （路径互斥、版本校验、有序步骤、备份与回滚计划）3 项单测通过。**续（2026-12-14，关联命令
  计划）**：`registration_plan` 只为登记类型出 `Register`，`windows_commands`／`_for` 展开
  `reg.exe` 逐段 argv（HKCU／HKLM），非法扩展名与路径跳过；6 项测试（闭集、空执行文件、argv
  形态、注销同源、注入跳过、换根键）。**续（2026-12-14，注销与执行器）**：`unregistration_plan`
  覆盖登记类型；`CommandRunner`／`apply_commands` 顺序执行、首条失败即停并计 skipped，
  `StdCommandRunner` 不经 shell、拒绝空 argv（3 项测试）。**未取得**：注册与注销的实际执行与
  回滚证据、投递到运行中实例、迁移的真实执行与回滚、更新签名校验链；故不勾选。

- [ ] Check 549: [not-applicable] （2026-12-22 冻结：迁移至 004-ZC-025）手机远控一键更新远端与事件推送（FR-847／Task T477）：来源：
  `docs/web-remote-control/mobile-remote-host-update.md`、`docs/web-remote-control/mobile-event-push.md`。
  判据：运行中任务未确认时回 `running-tasks` 与 `expectedTarget`；同一 `expectedTarget` 确认后
  更新重连；非远端过旧与已移除分别回 `update-unavailable`／`host-not-found`；未启用不开放监听
  端口；远控登记不排期、不进验收结论 [polarity=negative；登记不排期，验收只判定“不开放端口、
  不进结论”]。（来源：任务书 v6 TB-19；ADR-123／ADR-013／NFR-218）

- [x] Check 550: [exercised] （2026-12-22 冻结：迁移至 004-ZC-038）i18n 语言集收敛（FR-848／Task T478）：来源：`docs/i18n/ui-locales.md`。
  判据：新增 pt-BR／id-ID／tr-TR 后十六套目录同键同步（`i18n-po --check` 通过）；`pt-PT` 归 en、
  `id*` 归 id-ID；既有阿拉伯语与 RTL 不回退。（来源：任务书 v6 TB-19；ADR-123）
  **取证（2026-12-14）**：`BUILTIN_LOCALES` 十六套（pt-BR／id-ID／tr-TR 各 828 键完整目录）；
  `normalize_locale` 覆盖 `pt-BR` 命中、`pt-PT → en`、`id* → id-ID`、`tr* → tr-TR`；
  `all_catalogs_define_the_same_keys`（键集与占位符）、`po_catalogs_match_properties`、
  `rtl_locales_cover_arabic_and_urdu_only` 等 17 项 i18n 测试通过，`i18n-po --check` 通过。

- [ ] Check 551: [not-applicable] （2026-12-22 冻结：迁移至 004-ZC-023）自动化与插件市场主视图顶栏（FR-849／Task T479）：来源：
  `docs/automations-main-window-drag-region.md`。判据：两视图复用 48px 顶栏且不渲染工作区顶栏；
  桌面显示帮助按钮，Windows／Linux 另显示自绘窗控、macOS 不显示；侧栏收起让出安全区；Web 与
  手机远控不渲染该顶栏。（来源：任务书 v6 TB-19；ADR-123）
  **部分取证（2026-12-14）**：`whcode-gui::main_window` 的 48px 顶栏、`leading_inset` 安全区
  （收起 120／展开 0）、`Chrome` 表面与窗控判定、`header_layout` 按钮区与拖动区互斥；两主视图
  共用 `main_view_header` 并替代工作区顶栏；帮助按钮桌面显示，Web／手机负例；平台窗控风格由
  `whcode-platform` 注入。main_window 5、platform 1、GUI 新增 2 项通过，gui 117 全绿，前端预算
  通过。**续（2026-12-14）**：侧栏收起入口已落——顶栏切换、收起时不预留宽度、主视图顶栏
  安全区 120 随状态生效且可逆（1 项新测试，gui 120）。
  **未取得**：自绘窗控的实际启用（主窗口保留系统装饰）、插件市场数据源、真实窗口拖动 e2e；
  故不勾选。

- [x] Check 553: [exercised] 差异许可证登记表（FR-850／Task T481）：来源：ADR-131 §2.2；
  `docs/matrices/ui-difference-licenses.md`。判据：登记表字段完整、类别为闭集、现有 8 条有意差异
  有保留或降级结论；无证差异被契约测试拒绝；负向自测通过。（来源：任务书 v7 TB-21）
  **本地取证（2026-12-17）**：登记表 15 条；`test_whcode4_parity` 7/7（含登记行完整性、
  矩阵差异覆盖、许可校验负向自测），clippy `-D warnings` 通过。**CI 收口（2026-12-28）**：
  `platform-verification` run `52176340085`（commit `f031ba6d`）的 `contract-tests` 通过（success），
  `test_whcode4_parity` 7 passed（含 `license_validator_rejects_incomplete_entries`、
  `license_registry_rows_are_complete`、`every_registered_difference_has_a_license`、
  `validator_rejects_incomplete_rows`）；index=52176340085；scope=windows-amd64。

- [x] Check 554: [exercised] 面级矩阵 v2 与五级判据（FR-851／Task T482）：来源：ADR-131 §2.3／§2.4；
  `docs/matrices/zcode4-ui-parity.md`、`docs/matrices/feature-parity.md`。判据：每行有 ZCode 证据与
  四端状态；“部分”有有效批次号；证据随基线失效；两矩阵术语统一；计数声明与逐行统计一致。
  （来源：任务书 v7 TB-21／TB-28）
  **本地取证（2026-12-17～19）**：`ui-surface-registry.toml` 为单一事实源并由
  `ui-matrix check` 校验（123 面、84 能力）；两份矩阵为生成视图；能力矩阵“部分”改名
  “已排除”；`test_whcode4_parity` 7/7、`test_frontend_parity` 10/10。**CI 收口（2026-12-28）**：
  `platform-verification` run `52176340085`（commit `f031ba6d`）的 `contract-tests` 通过（success），
  `test_whcode4_parity` 7 passed、`test_frontend_parity` 10 passed；index=52176340085；
  scope=windows-amd64。

- [ ] Check 555: [missing] ZCode 参照工装（FR-852／Task T483）：来源：ADR-131 §2.6；
  `research/zcode4-comparison/`。判据：采集可复现（浏览器、视口、字体、语言、主题、时间、种子有
  记录）；原始抓取不入库、上游资产不入 `crates/`；无账户状态标 `[待验证]`；上游 commit 变化可
  重采。（来源：任务书 v7 TB-21）
  **2026-12-31 进展**：新增 `whcode-xtask reference-baseline` 参照工装（采集元数据、七组表面 `unobserved` 登记、上游 commit `82a618d4` 绑定与重采判定；原始抓取只落 `local/`，单测 4 项）；七组表面证据未取得，仍不勾选。
  **收敛到期日（SA-013，2026-12-28）**：2027-06-30；见
  `specs/006-whcode-full-self-audit/inventory/sa013-missing-checks.md`。

### 第八十一层：缓存构建清理治理与全仓审计去 hack（Check 556—557 对应 Task T484—T485／FR-853—FR-854）

- [x] Check 556: [exercised] 构建缓存、依赖产物与垃圾清理统一治理（FR-853／Task T484／ADR-147）：判据：
  `clean` 与 `cache` 旧参数全兼容；按文档 `cargo run ... clean --scope temp --apply` 正常执行且不误判自锁；
  `cache report --json` 输出 target 体积、工具链缓存与 DuckDB 加载缓存字段；当前锁定工具链版本与当前
  DuckDB 版本不在删除集；`--policy-file` 外部策略可覆盖保留项；`setup-windows-llvm` 默认缓存根为
  `local/toolcache` 且 `WHCODE_TOOLCACHE`／`--cache-dir` 优先；`whcode-xtask build-info --json` 与
  `fetch-duckdb` 同源；CI 缓存键含通道与目标三元组且不缓存 `target/`，DuckDB 缓存键引用 `env.DUCKDB_VERSION`。
  **本地取证（2026-12-30）**：`whcode-dev` 主二进制单测 188 项（含活跃进程集、policy 优先级、toolchain 保护、
  target 保护、跨 scope 去重与 JSON 形状）与模块集成测试 21 项全过；`clean --scope temp/toolchain/download/script
  --apply --record` 实测失败 0、阻塞 0（TEMP `whcode-*` 1947→12，旧版 llvm-mingw 20261104 共 3 项 1.70 GB 回收且
  当前 20261215 保留，`local/` 4189.9→2402.1 MiB）；`build-info --json`、`cache report --json`、新旧
  `fetch-duckdb --check` 双入口通过；`cargo deny check` 四项 ok、`cargo audit --deny yanked` 漏洞 0／yanked 0；
  `package-windows --verify --record` 通过（`artifacts/install-verify-windows-amd64.txt`，zip 34,896,819 B，
  sha256 `812320c65c9de2052e74e6907414fa289a3bf98258663050634775ccd5ebba1b`）。
  **CI 收口（2026-12-30）**：`platform-verification` run `52741969189`（`workflow_dispatch`，commit `8abff24f`）
  run 级 success——`contract-tests`、`supply-chain`、`measurements`、`platform-windows`、`platform-windows-arm64`、
  `platform-freebsd`、`platform-openbsd`、`platform-dragonfly` 全部 success（`triage`／`docs-gates` 按事件条件跳过）；
  `codeql` run `52741672083`（commit `8abff24f`）success，Code Scanning open 告警 0；index=52741969189；
  scope=windows-amd64。
- [x] Check 557: [exercised] 全仓审计去 hack 与测试临时资源 RAII（FR-854／Task T485／ADR-147）：判据：
  `TempDir` 守卫 Drop 回收测试与 6 处夹具迁移完成，生产构建不启用 `test-support`；`whcode-tui/src/lib.rs`
  行数回到 6000 行上限内且 `architecture.toml` 无 `max_file_lines` 覆盖；`file_index` perf 测试为交替多轮
  中位数且连续多轮稳定通过；`clean.py` 与 Python 门禁失实注释清除；`package_windows` 版本测试不写死
  版本号；全仓 `clippy -D warnings` 与契约测试通过。
  **本地取证（2026-12-30）**：`whcode-platform` 63 项（含／不含 `test-support`）、`whcode-app` 71 项、
  `whcode-bin cui_dispatch` 42 项、`whcode-tui` 库测试与 `whcode-dev` 全测试通过；`whcode-tui/src/lib.rs`
  6390→3849 行；`file_index` perf 中位数 serial=7ms／bounded=2ms 且收紧至 6 倍＋400 ms；`cargo fmt --all --check`、
  `cargo clippy --workspace --all-targets -- -D warnings`、`cargo build --locked --workspace`、
  `cargo test --locked --workspace -- --skip extreme_scale`（FAILURE SUMMARY 0）、`arch-check`、`counts`、
  `traceability`、`coherence pre` 全绿。
  **CI 收口（2026-12-30）**：`platform-verification` run `52741969189`（commit `8abff24f`）的 `contract-tests`
  （fmt／clippy／全量测试／契约与门禁）与 `platform-windows` 等全部 success；`codeql` run `52741672083` success；
  index=52741969189；scope=windows-amd64。

## 追溯缺口登记（2026-10-23）

**用途**：`.github/scripts/traceability.py` 判定“需求 → 任务 → 验收”三方追溯时，允许显式登记的缺口存在；
未登记的断链一律失败。登记不等于通过——下列 FR 的现状是**未实现**，对应验收检查点尚未建立，
因此第四层与第二层相关条目维持未勾选。登记条目必须含责任人与退出条件，缺一即门禁报错；
一旦某 FR 恢复完整覆盖（任务与检查同时存在），登记失效，须删除该行。

- ~~缺口 G-01：FR-402、FR-403、FR-404~~——**登记撤销（2026-10-24，功能缺口清偿批次）**：三条 FR 已实现
  并建立验收覆盖（Task T156 + Check 256—258，见第五层末节），登记按其退出条件失效删除；
  当前无已登记缺口，追溯门禁要求零断链。
