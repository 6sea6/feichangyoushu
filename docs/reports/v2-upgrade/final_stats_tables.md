# 全题库2160题 V2 升级验收统计表

本表覆盖合并快照中的 **2,160 题 / 33,699 条有向边**。
选题清单用于归属波次，分类预览不计入合并统计。

## 一、题量与可用性

| 波次 | 选题数 | 题数 | usable | needs_review | 可用率 | 几何 | 代数 | parts | 新增 TikZ |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Baseline | 492 | 492 | 475 | 17 | 96.54% | 343 | 149 | 584 | N/A |
| W1 | 126 | 126 | 118 | 8 | 93.65% | 76 | 50 | 173 | 25 |
| W2 | 204 | 204 | 189 | 15 | 92.65% | 204 | 0 | 237 | 45 |
| W3 | 197 | 197 | 183 | 14 | 92.89% | 197 | 0 | 233 | 41 |
| W4 | 260 | 260 | 249 | 11 | 95.77% | 212 | 48 | 367 | 83 |
| W5 | 356 | 356 | 343 | 13 | 96.35% | 0 | 356 | 404 | 0 |
| W6 | 299 | 299 | 286 | 13 | 95.65% | 0 | 299 | 319 | 0 |
| W7 | 226 | 226 | 221 | 5 | 97.79% | 0 | 226 | 352 | 0 |
| 合并总计 | — | 2160 | 2064 | 96 | 95.56% | 1032 | 1128 | 2669 | 194 |

| 波次 | 来源章节 | 题数 | usable | needs_review | 可用率 | 几何 | 代数 | parts | 新增 TikZ |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Baseline | 未挂教材节点 | 285 | 281 | 4 | 98.60% | 249 | 36 | 363 | N/A |
| Baseline | 第15章 | 86 | 81 | 5 | 94.19% | 86 | 0 | 97 | N/A |
| Baseline | 第17章 | 113 | 105 | 8 | 92.92% | 0 | 113 | 114 | N/A |
| Baseline | 篇章级或其他节点 | 8 | 8 | 0 | 100.00% | 8 | 0 | 10 | N/A |
| W1 | 第15章 轴对称 | 76 | 72 | 4 | 94.74% | 76 | 0 | 104 | 24 |
| W1 | 第17章 因式分解 | 50 | 46 | 4 | 92.00% | 0 | 50 | 69 | 1 |
| W2 | 第20章 勾股定理 | 106 | 98 | 8 | 92.45% | 106 | 0 | 127 | 29 |
| W2 | 第21章 四边形（1） | 98 | 91 | 7 | 92.86% | 98 | 0 | 110 | 16 |
| W3 | 第14章 全等三角形 | 197 | 183 | 14 | 92.89% | 197 | 0 | 233 | 41 |
| W4 | 周末作业 | 260 | 249 | 11 | 95.77% | 212 | 48 | 367 | 83 |
| W5 | 第16章 整式的乘法 | 356 | 343 | 13 | 96.35% | 0 | 356 | 404 | 0 |
| W6 | 第18章 分式 | 299 | 286 | 13 | 95.65% | 0 | 299 | 319 | 0 |
| W7 | 第19章 二次根式 | 226 | 221 | 5 | 97.79% | 0 | 226 | 352 | 0 |

| W4 首节点章节 | 题数 | usable | needs_review | 可用率 | 几何 | 代数 | parts | 新增 TikZ |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 第13章 | 1 | 1 | 0 | 100.00% | 1 | 0 | 1 | 1 |
| 第14章 | 125 | 117 | 8 | 93.60% | 125 | 0 | 169 | 49 |
| 第15章 | 81 | 79 | 2 | 97.53% | 81 | 0 | 114 | 28 |
| 第16章 | 41 | 40 | 1 | 97.56% | 0 | 41 | 66 | 0 |
| 第17章 | 6 | 6 | 0 | 100.00% | 0 | 6 | 9 | 0 |
| 第4章 | 1 | 1 | 0 | 100.00% | 0 | 1 | 1 | 0 |
| 篇章级或其他节点 | 5 | 5 | 0 | 100.00% | 5 | 0 | 7 | 5 |

新增 TikZ 按非 Baseline 最终答案内嵌 SVG 计数。Baseline 沿用历史口径，首次挂载的教材节点用于归章。

## 二、V2 模型覆盖

主模型 2669 次，覆盖 59 个。副模型 1078 次，覆盖 50 个。主副合计覆盖 61/63 个。

### Top 15 · 主模型

| 模型 ID | 模型名 | 主 | 副 | 合计 |
| --- | --- | --- | --- | --- |
| radical_operations | 二次根式运算 | 348 | 5 | 353 |
| polynomial_operations | 整式运算 | 271 | 76 | 347 |
| fraction_operations | 分式运算与化简求值 | 203 | 15 | 218 |
| multiplication_identity | 乘法公式计算 | 196 | 106 | 302 |
| triangle_congruence | 三角形全等证明与对应量 | 114 | 65 | 179 |
| algebra_parameters | 代数恒等与参数求值 | 79 | 48 | 127 |
| congruence_criteria | 三角形全等判定辨析 | 75 | 6 | 81 |
| rational_equations | 分式方程与应用 | 75 | 0 | 75 |
| isosceles_angles | 等腰三角形角度关系 | 62 | 63 | 125 |
| pythagoras_application | 梯子旗杆等勾股应用 | 58 | 17 | 75 |
| factorization_multi_step | 综合多步与分组十字分解 | 57 | 7 | 64 |
| coordinate_reflection | 坐标轴对称求坐标 | 56 | 10 | 66 |
| perpendicular_bisector | 垂直平分线保距转化 | 50 | 16 | 66 |
| congruence_correspondence | 全等三角形对应元素 | 49 | 23 | 72 |
| equilateral_properties | 等边三角形性质 | 49 | 37 | 86 |

### Top 15 · 副模型

| 模型 ID | 模型名 | 主 | 副 | 合计 |
| --- | --- | --- | --- | --- |
| multiplication_identity | 乘法公式计算 | 196 | 106 | 302 |
| angle_chasing | 三角形内外角计算 | 45 | 102 | 147 |
| polynomial_operations | 整式运算 | 271 | 76 | 347 |
| factorization_diff_squares | 平方差公式分解因式 | 22 | 75 | 97 |
| triangle_congruence | 三角形全等证明与对应量 | 114 | 65 | 179 |
| isosceles_angles | 等腰三角形角度关系 | 62 | 63 | 125 |
| factorization_perfect_square | 完全平方公式分解因式 | 18 | 53 | 71 |
| algebra_parameters | 代数恒等与参数求值 | 79 | 48 | 127 |
| factorization_common_factor | 提公因式法分解因式 | 48 | 45 | 93 |
| area_transformation | 等底等高与面积转化 | 48 | 39 | 87 |
| equilateral_properties | 等边三角形性质 | 49 | 37 | 86 |
| linear_equations | 一次方程或方程组 | 4 | 37 | 41 |
| isosceles_axis | 等腰三线合一 | 30 | 27 | 57 |
| angle_bisector_distance | 角平分线到边等距 | 40 | 23 | 63 |
| congruence_correspondence | 全等三角形对应元素 | 49 | 23 | 72 |

### Top 15 · 合计

| 模型 ID | 模型名 | 主 | 副 | 合计 |
| --- | --- | --- | --- | --- |
| radical_operations | 二次根式运算 | 348 | 5 | 353 |
| polynomial_operations | 整式运算 | 271 | 76 | 347 |
| multiplication_identity | 乘法公式计算 | 196 | 106 | 302 |
| fraction_operations | 分式运算与化简求值 | 203 | 15 | 218 |
| triangle_congruence | 三角形全等证明与对应量 | 114 | 65 | 179 |
| angle_chasing | 三角形内外角计算 | 45 | 102 | 147 |
| algebra_parameters | 代数恒等与参数求值 | 79 | 48 | 127 |
| isosceles_angles | 等腰三角形角度关系 | 62 | 63 | 125 |
| factorization_diff_squares | 平方差公式分解因式 | 22 | 75 | 97 |
| factorization_common_factor | 提公因式法分解因式 | 48 | 45 | 93 |
| area_transformation | 等底等高与面积转化 | 48 | 39 | 87 |
| equilateral_properties | 等边三角形性质 | 49 | 37 | 86 |
| congruence_criteria | 三角形全等判定辨析 | 75 | 6 | 81 |
| pythagoras_application | 梯子旗杆等勾股应用 | 58 | 17 | 75 |
| rational_equations | 分式方程与应用 | 75 | 0 | 75 |

### 零命中

| 模型 ID | 模型名 | 主 | 副 | 合计 |
| --- | --- | --- | --- | --- |
| function_graph | 函数图象与坐标关系 | 0 | 0 | 0 |
| rhombus_properties | 菱形性质与判定 | 0 | 0 | 0 |

### 低频（1–2 次）

| 模型 ID | 模型名 | 主 | 副 | 合计 |
| --- | --- | --- | --- | --- |
| midpoint_quadrilateral | 中点四边形 | 1 | 0 | 1 |
| paper_folding_holes | 折纸穿孔与展开 | 2 | 0 | 2 |
| parallelogram_coordinates | 平行四边形顶点坐标 | 2 | 0 | 2 |
| rectangle_properties | 矩形性质与判定 | 0 | 2 | 2 |

### 全部模型

| 模型 ID | 模型名 | 主 | 副 | 合计 |
| --- | --- | --- | --- | --- |
| aas_perpendiculars | 一线三垂直全等转化 | 41 | 1 | 42 |
| algebra_parameters | 代数恒等与参数求值 | 79 | 48 | 127 |
| altitude_pythagoras | 作高分解直角三角形 | 16 | 9 | 25 |
| angle_bisector_distance | 角平分线到边等距 | 40 | 23 | 63 |
| angle_bisector_test | 等距判定角平分线 | 26 | 4 | 30 |
| angle_chasing | 三角形内外角计算 | 45 | 102 | 147 |
| area_identity | 面积拼图验证恒等式 | 31 | 11 | 42 |
| area_transformation | 等底等高与面积转化 | 48 | 39 | 87 |
| composite_unassigned | 综合或独立题型（待归属） | 17 | 0 | 17 |
| congruence_correspondence | 全等三角形对应元素 | 49 | 23 | 72 |
| congruence_criteria | 三角形全等判定辨析 | 75 | 6 | 81 |
| coordinate_reflection | 坐标轴对称求坐标 | 56 | 10 | 66 |
| cut_extend_congruence | 截长补短构造全等 | 17 | 2 | 19 |
| distance_pythagoras | 坐标或网格距离 | 27 | 8 | 35 |
| double_reflection_shortest | 两边界反射最短路径 | 6 | 0 | 6 |
| equilateral_properties | 等边三角形性质 | 49 | 37 | 86 |
| factorization | 因式分解综合与应用 | 10 | 3 | 13 |
| factorization_common_factor | 提公因式法分解因式 | 48 | 45 | 93 |
| factorization_concepts | 因式分解概念与公因式辨析 | 26 | 0 | 26 |
| factorization_diff_squares | 平方差公式分解因式 | 22 | 75 | 97 |
| factorization_multi_step | 综合多步与分组十字分解 | 57 | 7 | 64 |
| factorization_perfect_square | 完全平方公式分解因式 | 18 | 53 | 71 |
| folding_angle | 折叠保角与角度关系 | 6 | 6 | 12 |
| folding_pythagoras | 折叠保距与勾股方程 | 6 | 0 | 6 |
| fraction_operations | 分式运算与化简求值 | 203 | 15 | 218 |
| function_graph | 函数图象与坐标关系 | 0 | 0 | 0 |
| geometry_concepts | 几何概念与定义填空 | 26 | 1 | 27 |
| geometry_statements | 几何命题真假辨析 | 12 | 4 | 16 |
| hl_congruence | 斜边直角边全等 | 44 | 12 | 56 |
| isosceles_angles | 等腰三角形角度关系 | 62 | 63 | 125 |
| isosceles_axis | 等腰三线合一 | 30 | 27 | 57 |
| isosceles_cases | 腰底或顶底角分类讨论 | 23 | 3 | 26 |
| isosceles_parallel | 角平分线与平行推出等腰 | 17 | 3 | 20 |
| linear_equations | 一次方程或方程组 | 4 | 37 | 41 |
| median_extension | 倍长中线构造全等 | 14 | 0 | 14 |
| midpoint_aas | 中点两侧平行或垂线全等 | 12 | 3 | 15 |
| midpoint_quadrilateral | 中点四边形 | 1 | 0 | 1 |
| multiplication_identity | 乘法公式计算 | 196 | 106 | 302 |
| paper_folding_holes | 折纸穿孔与展开 | 2 | 0 | 2 |
| parallelogram_coordinates | 平行四边形顶点坐标 | 2 | 0 | 2 |
| parallelogram_diagonals | 平行四边形对角线平分 | 12 | 4 | 16 |
| parallelogram_properties | 平行四边形边角性质 | 14 | 17 | 31 |
| parallelogram_test | 平行四边形判定 | 30 | 3 | 33 |
| perpendicular_bisector | 垂直平分线保距转化 | 50 | 16 | 66 |
| perpendicular_bisector_test | 等距判定垂直平分线 | 10 | 5 | 15 |
| polynomial_operations | 整式运算 | 271 | 76 | 347 |
| pythagoras_application | 梯子旗杆等勾股应用 | 58 | 17 | 75 |
| pythagoras_cases | 未指斜边的勾股分类 | 4 | 1 | 5 |
| pythagoras_converse | 勾股逆定理判直角 | 42 | 7 | 49 |
| radical_operations | 二次根式运算 | 348 | 5 | 353 |
| rational_equations | 分式方程与应用 | 75 | 0 | 75 |
| rectangle_properties | 矩形性质与判定 | 0 | 2 | 2 |
| reflection_shortest | 单直线反射最短路径 | 23 | 3 | 26 |
| rhombus_properties | 菱形性质与判定 | 0 | 0 | 0 |
| rotation_congruence | 旋转拼接全等 | 47 | 9 | 56 |
| square_properties | 正方形性质与判定 | 0 | 7 | 7 |
| surface_unfolding | 立体侧面展开最短路 | 11 | 0 | 11 |
| symmetry_concepts | 轴对称定义与性质辨析 | 42 | 12 | 54 |
| symmetry_construction | 轴对称作图 | 20 | 21 | 41 |
| translation_bridge | 平移消去定长段求最短路径 | 6 | 0 | 6 |
| triangle_congruence | 三角形全等证明与对应量 | 114 | 65 | 179 |
| triangle_inequality | 三角形三边关系 | 2 | 19 | 21 |
| triangle_midline | 三角形中位线转化 | 27 | 3 | 30 |

## 三、教材节点

| 节点前缀 | 去重节点 | 挂载次数 | 覆盖题数 |
| --- | --- | --- | --- |
| 8a | 34 | 1833 | 1492 |
| 8b | 14 | 518 | 432 |
| other | 9 | 15 | 13 |

| 互斥覆盖组 | 题数 |
| --- | --- |
| 仅八上 | 1443 |
| 仅八下 | 383 |
| 八上八下兼挂 | 49 |
| 仅其他前缀 | 0 |
| 未挂节点 | 285 |

## 四、有向边分布与规则检查

| 源波 | 有向边 | equivalent | variant | related | reject | 默认边 | 源波题数 | 默认边/题 | 实际发边题 | 跨波 | 跨波默认 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Baseline | 12022 | 148 | 1714 | 4837 | 5323 | 1862 | 492 | 3.78 | 475 | 2855 | 684 |
| W1 | 1952 | 48 | 397 | 1213 | 294 | 445 | 126 | 3.53 | 119 | 1339 | 304 |
| W2 | 2606 | 10 | 423 | 1653 | 520 | 433 | 204 | 2.12 | 190 | 820 | 151 |
| W3 | 2768 | 13 | 380 | 1508 | 867 | 393 | 197 | 1.99 | 184 | 1236 | 204 |
| W4 | 3544 | 64 | 822 | 1452 | 1206 | 886 | 260 | 3.41 | 251 | 1915 | 509 |
| W5 | 4550 | 84 | 649 | 2411 | 1406 | 733 | 356 | 2.06 | 345 | 1013 | 147 |
| W6 | 3605 | 65 | 760 | 2211 | 569 | 825 | 299 | 2.76 | 287 | 426 | 26 |
| W7 | 2652 | 65 | 652 | 1417 | 518 | 717 | 226 | 3.17 | 221 | 288 | 2 |
| 总计 | 33699 | 497 | 5797 | 16702 | 10703 | 6294 | 2160 | 2.91 | 2072 | 9892 | 2027 |

| 源波 | 目标波 | 有向边 |
| --- | --- | --- |
| Baseline | Baseline | 9167 |
| Baseline | W1 | 625 |
| Baseline | W2 | 564 |
| Baseline | W3 | 296 |
| Baseline | W4 | 876 |
| Baseline | W5 | 278 |
| Baseline | W6 | 152 |
| Baseline | W7 | 64 |
| W1 | Baseline | 831 |
| W1 | W1 | 613 |
| W1 | W2 | 41 |
| W1 | W3 | 55 |
| W1 | W4 | 299 |
| W1 | W5 | 66 |
| W1 | W6 | 22 |
| W1 | W7 | 25 |
| W2 | Baseline | 553 |
| W2 | W1 | 65 |
| W2 | W2 | 1786 |
| W2 | W3 | 89 |
| W2 | W4 | 113 |
| W3 | Baseline | 409 |
| W3 | W1 | 129 |
| W3 | W2 | 160 |
| W3 | W3 | 1532 |
| W3 | W4 | 538 |
| W4 | Baseline | 709 |
| W4 | W1 | 250 |
| W4 | W2 | 122 |
| W4 | W3 | 451 |
| W4 | W4 | 1629 |
| W4 | W5 | 334 |
| W4 | W6 | 20 |
| W4 | W7 | 29 |
| W5 | Baseline | 125 |
| W5 | W1 | 58 |
| W5 | W4 | 521 |
| W5 | W5 | 3537 |
| W5 | W6 | 125 |
| W5 | W7 | 184 |
| W6 | Baseline | 78 |
| W6 | W1 | 12 |
| W6 | W4 | 39 |
| W6 | W5 | 184 |
| W6 | W6 | 3179 |
| W6 | W7 | 113 |
| W7 | Baseline | 25 |
| W7 | W1 | 9 |
| W7 | W4 | 29 |
| W7 | W5 | 173 |
| W7 | W6 | 52 |
| W7 | W7 | 2364 |

| 等级 | lint 规则 | 命中 |
| --- | --- | --- |
| 硬错误 | self_loop | 0 |
| 硬错误 | duplicate_key | 0 |
| 硬错误 | missing_profile | 0 |
| 硬错误 | invalid_source_scope | 0 |
| 硬错误 | invalid_target_scope | 0 |
| 硬错误 | default_edge_needs_review | 0 |
| 硬错误 | cross_domain_default | 0 |
| 硬错误 | concept_firewall | 0 |
| 软告警 | cross_grade_8a_to_8b_default | 1 |
| 软告警 | ch16_ch17_reverse_default | 5 |
| 软告警 | asymmetric_multipart_whole_default | 12 |
| 软告警 | reason_len | 350 |
| 软告警 | weak_diff_zh | 65 |
| 软告警 | mutual_mismatch | 418 |
| 软告警 | prior_reverse_tier_diff | 0 |

| 精确互逆指标 | 数量 |
| --- | --- |
| pairs | 10845 |
| same_tier | 10498 |
| different_tier | 347 |
| same_reason | 5624 |
| default_vs_reject | 0 |
| edges_outside_unique_reverse_pairs | 12009 |

| 互逆档位组合 | 对数 |
| --- | --- |
| equivalent / equivalent | 225 |
| equivalent / related | 3 |
| equivalent / variant | 13 |
| reject / reject | 3126 |
| reject / related | 192 |
| related / related | 4884 |
| related / variant | 139 |
| variant / variant | 2263 |

精确互逆以完整题目与问位四元组反转为准，每对只计一次。跨波只计两端归属均已识别的边。按实际发边题计的默认均值为 3.04。

## 五、needs_review 缺陷

| 主因 | Baseline | W1 | W2 | W3 | W4 | W5 | W6 | W7 | 合计 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 其他待人工归类 | 8 | 4 | 12 | 9 | 5 | 2 | 0 | 1 | 41 |
| 分问或校验解析异常 | 1 | 0 | 0 | 0 | 1 | 1 | 0 | 0 | 3 |
| 印刷、OCR 或排版错漏 | 0 | 1 | 0 | 0 | 1 | 5 | 8 | 4 | 19 |
| 定量过约束或不可实现 | 0 | 1 | 0 | 1 | 2 | 0 | 0 | 0 | 4 |
| 知识卡或无作答任务 | 0 | 0 | 1 | 0 | 0 | 4 | 1 | 0 | 6 |
| 解答需补证、纠错或独立核定 | 8 | 2 | 2 | 4 | 2 | 1 | 1 | 0 | 20 |
| 题型元数据误标 | 0 | 0 | 0 | 0 | 0 | 0 | 3 | 0 | 3 |

共 96 题，按 reasons 的有序关键词规则逐题归一个主因，保留原理由供复核。

| 波次 | source_key | 主因 | 原理由 |
| --- | --- | --- | --- |
| Baseline | pdf:0502858836fd:q24 | 解答需补证、纠错或独立核定 | 图上向外延长顺序未写入射线条件，需教师确认图示位置为有效约束；正式原稿答案不受影响。 |
| Baseline | math-weekend-and-lesson-practice-20261012:weekend-homework:w2-q4 | 其他待人工归类 | 批准图额外给出BC=EF，改变“不能判定”的条件集合；不作强推荐或教师草稿展示。 / 题干与图上双刻线的条件范围需教师确认；原正文的待复核与确认提示移入此审核说明。 |
| Baseline | new-bank-20261116:pdf-20:feedback:q2 | 其他待人工归类 | 原题全部pages与资产均未给两只鼹鼠共同起点，方向、速度、时间不足以确定两鼠距离；不补造共同起点。 |
| Baseline | new-bank-20261116:pdf-35:solution:q24 | 其他待人工归类 | 已核看两页批准图；第（2）问可猜测∠DBE=90°+∠C/2，但尚未完成与图形位置一致的初中合成证明，不将未经完整核验的解题链标为usable。 |
| Baseline | math-weekend-and-lesson-practice-20261012:lesson-practice:ch15-l07-feedback-q1 | 分问或校验解析异常 | 数学核对得斜边4厘米，与选项B一致。原生校验在usable状态下报告选择字母B与草稿最终计算结果不一致，需复核带括号单位的数值解析。 |
| Baseline | math-weekend-and-lesson-practice-20261012:lesson-practice:ch15-l10-choice-q2 | 解答需补证、纠错或独立核定 | 答案B正确，但D项解析末句漏除线段所在直线：该直线也经过中点且不垂直于线段，本身就是对称轴。 |
| Baseline | math-weekend-and-lesson-practice-20261012:lesson-practice:ch15-l10-choice-q1 | 其他待人工归类 | 题页仅有一道单选题，图（1）至（4）是选项引用的图号；原生校验将图号误识别为四个分问。保留整题范围，原答B与题图相符。 |
| Baseline | math-weekend-and-lesson-practice-20261012:lesson-practice:ch15-l02-knowledge-q2 | 解答需补证、纠错或独立核定 | 源题固定文字未限定对应点不重合，答案已补“不重合的对应点”说明，留待核对源题措辞。 |
| Baseline | math-weekend-and-lesson-practice-20261012:lesson-practice:ch15-l02-basic-q1 | 其他待人工归类 | 选项C及答图对所示三角形成立，但仅给AC＜BC不能保证AC的垂直平分线与线段BC相交。要使P位于BC内部，还需AB＜BC。 |
| Baseline | math-weekend-and-lesson-practice-20261012:lesson-practice:ch17-l02-s1-q1 | 其他待人工归类 | 题型为填空题，但题面已完整给出单项式、多项式，没有设空或提问。 |
| Baseline | math-weekend-and-lesson-practice-20261012:lesson-practice:ch17-l02-s2-q1 | 其他待人工归类 | A项4ab和C项2ab都是公因式，只有明确要求最大公因式才能唯一选A。 |
| Baseline | math-weekend-and-lesson-practice-20261012:lesson-practice:ch17-l03-s1-q2 | 其他待人工归类 | 题型为填空题，但两个编号条目都已给出完整特征，无设空或提问。 |
| Baseline | math-weekend-and-lesson-practice-20261012:lesson-practice:ch17-l04-s1-q2 | 解答需补证、纠错或独立核定 | 第（2）问题干称“中间两项的乘积”，但完全平方式只有一个中间项；解答按“中间项”作答，需核对题干。 |
| Baseline | math-weekend-and-lesson-practice-20261012:lesson-practice:ch17-l06-s1-q1 | 解答需补证、纠错或独立核定 | 题号1与首项减号连写在同一公式中。按显示的常数项1计算，答案A少了1。 |
| Baseline | math-weekend-and-lesson-practice-20261012:lesson-practice:ch17-l06-s1-q2 | 解答需补证、纠错或独立核定 | 两小问的MathML分别将+4和+12并入指数，显示的式子与答案实际分解的式子不同。 |
| Baseline | math-weekend-and-lesson-practice-20261012:lesson-practice:ch17-l06-s2-q4 | 解答需补证、纠错或独立核定 | 第（2）问的MathML把+8并入n的指数，答案按另有加项8mn处理。 |
| Baseline | math-weekend-and-lesson-practice-20261012:lesson-practice:ch17-l06-s3-q5 | 解答需补证、纠错或独立核定 | 待分解式中+6被并入a的指数，答案按独立加项6a处理。 |
| W1 | math-weekend-and-lesson-practice-20261012:lesson-practice:l11-point2-q3 | 其他待人工归类 | 源题无原图，且未限定交点E为线段AC的内点。若△ABC为等边三角形，E=C也满足AE=BC，此时∠A=60°；现答仅给出E为内点时的40°，漏掉端点解。 |
| W1 | math-weekend-and-lesson-practice-20261012:lesson-practice:ch17-l08-s1-q2 | 印刷、OCR 或排版错漏 | 原题C、D两项完全相同，可能存在选项转录重复；展开核对后A仍为唯一正确选项。 |
| W1 | math-weekend-and-lesson-practice-20261012:lesson-practice:ch17-l08-s2-q7 | 解答需补证、纠错或独立核定 | ③不是恒等变形：右边展开后二次项为x²，左边为3x²。解析只讨论右端形式，未指出等式本身有误。 |
| W1 | new-bank-20261116:pdf-04:review:q5 | 其他待人工归类 | 区间内满足整除的整数有80、82、85；题面称“这两个整数”易被理解为仅有两个。按所给选项仍只有C成对满足。 |
| W1 | new-bank-20261116:pdf-38:choice:q2 | 解答需补证、纠错或独立核定 | 题干只问公因式，A、B、C均能整除两项。按解答取系数最大公约数和字母最低次幂的意图，应限定为最大公因式才唯一选B。 |
| W1 | math-weekend-and-lesson-practice-20261012:lesson-practice:l08-advanced-q10 | 其他待人工归类 | 第（1）问允许M=B、N=C，此时Q=B，∠BQM无定义；若M=C、N=A，原外角证明退化。第（2）问的交点Q在AM向A外的延长线上，须明确为两直线的交点。 |
| W1 | math-weekend-and-lesson-practice-20261012:lesson-practice:l08-core-q11 | 其他待人工归类 | 第（1）问须限定D为BC内点。取C(0,0)、B(−1,0)、A(−1/2,√3/2)、E(1,√3)，令D=C，仍满足角与角平分线条件，但CA=1、CD=0、CE=2，故CA≠CD+CE。 |
| W1 | math-weekend-and-lesson-practice-20261012:lesson-practice:l10-ext-extension-q1 | 定量过约束或不可实现 | 批准原图在EC旁标有a，疑为错标。由AC=a、AE=a+b及∠CAE=120°可得EC大于a，与图上标注不相容；题干中的待证结论及按题干所作的证明成立。 |
| W2 | new-bank-20261116:pdf-07:review:q8 | 其他待人工归类 | 原答以筷子下端接触杯底为前提。题面只写置于杯中，若允许竖直插入10厘米而未触底，则露出10厘米，超出给出的7至8厘米；需明确下端接触杯底。 |
| W2 | new-bank-20261116:pdf-21:knowledge:q1 | 知识卡或无作答任务 | 题面已完整给出三个作图步骤，没有待填空格、指定要表示的数或待完成的指令，题型标为“待判断”。三处编号实际是步骤；另以斜边长画弧后须依目标数正负选定相应半轴。需核对这是知识说明还是练习。 |
| W2 | new-bank-20261116:pdf-23:feedback:q2 | 其他待人工归类 | 现答C按乙船全程沿同一直线航行求得；题面只给乙船航速和时间，未明确航向保持不变。若乙先沿甲的方向航行10海里，再沿反方向航行30海里，则乙距港20海里、与甲相距50海里，也符合数值条件，但初始航向与C不同。 |
| W2 | new-bank-20261116:pdf-31:knowledge:q2 | 解答需补证、纠错或独立核定 | 填空只要求“____分别相等的四边形是平行四边形”。“两组对边”和“两组对角”均给出正确判定，原答案只列前者；应明确按边判定或接受两种填写。 |
| W2 | new-bank-20261116:pdf-19:literacy:q17 | 其他待人工归类 | 题干只说木块为直角三角形，原图未标明直角顶点。原解取∠ABC=90°；若∠BAC=90°，同样可有AB=3、BC=4，此时BC中点D满足AD=OD=2，故OA≤4，达不到原解的2+√13。 |
| W2 | new-bank-20261116:pdf-24:path-type2:q5 | 其他待人工归类 | 图中依次经过C、D的指定三侧面展开后最短长为10，但文字仅说经过三个面。A与B同在另一侧面，其面对角线长√68；从A和B各在相邻侧面作任意小的折线绕行，再由该共面连接，可经三个侧面而总长小于10。需明确必须按图依次经过C、D所在两条棱。 |
| W2 | new-bank-20261116:pdf-25:choice:q5 | 其他待人工归类 | 原解取长方体体对角线13，需允许吸管从顶面顶点插入并抵达底面对角顶点。题干仅说明底部可任选，示意图插口也不在顶点。若插口固定在顶面中心，盒内最大长度为√601/2，最少露出约3.74 cm，而非3 cm。 |
| W2 | new-bank-20261116:pdf-26:integrated:q16 | 解答需补证、纠错或独立核定 | 原题只有两问，第（2）问的原解析用①②③列举三种中线情形。原生校验把分类编号当作子问，报“解析遗漏源题显式分问：第（2）问”；数学结论6或8成立，保留两问及原答案供复核。 |
| W2 | new-bank-20261116:pdf-28:advanced:q11 | 其他待人工归类 | 题干写A、C是离B最近的顶点，但图中A、C均为各自正六边形中B的对顶点，距离为边长的两倍；邻接顶点到B仅为一条边长。原解求120°用的是图上的对顶点。 |
| W2 | new-bank-20261116:pdf-30:advanced:q16 | 其他待人工归类 | 设AB＝t，取O为CD中点。其垂足沿BA方向距B为4＋t/2，在线段AB上须t≥8。例取AB＝4，则垂足在A外，最近端点为A，EF最小值为4√13，大于原答8√3。 |
| W2 | new-bank-20261116:pdf-31:feedback:q3 | 其他待人工归类 | 题干允许 E=C。取 B(0,0)、C(4,0)、A(1,1)、D(3,1) 且 E=C，则 AD∥BC、∠B＝∠C、DE＝DC 均成立。此时 ABED 是两底长分别为 4 和 2 的等腰梯形，AB 与 DE 不平行。须限定 E 为 BC 的内点。 |
| W2 | new-bank-20261116:pdf-31:basic:q7 | 其他待人工归类 | 两圆弧的“同侧”条件未总能唯一选中图示交点。取B(0,0)、C(1,0)、A(1,1)，D(2,1)及D(0,1)均满足同侧和两条半径；后一个选择使AB与CD交叉。需指定使ABCD不自交的弧交点，原判定定理本身成立。 |
| W2 | new-bank-20261116:pdf-32:basic:q5 | 其他待人工归类 | 结论①③成立、选B正确。第③项明列∠ADO＝∠CBO、∠AOD＝∠COB、OD＝OB，其中OD和OB是两已知角的夹边，所以所列条件对应ASA；原解标为AAS，未另列第三组等角。 / ②的坐标反例：取 O(0,0)、B(−25,0)、D(25,0)、A(−12,9)、C(20,−15)。两条对角线交于 O，OB＝OD＝25，且 AB²＝CD²＝250，但 OA＝15、OC＝25，AC 未被平分，因此 ABCD 不是平行四边形。 |
| W2 | new-bank-20261116:pdf-34:choice:q3 | 其他待人工归类 | 按平移性质，AB与A₁B₁平行且等长，AA₁与BB₁也平行且等长。因此选项A的两组对边平行、B的两组对边相等、C的一组对边平行且相等均可作为判据；原解只给C，题干未限定仅依据哪组边。 |
| W2 | new-bank-20261116:pdf-07:review:q16 | 其他待人工归类 | 第（2）问原证采用图示B、D、E、C的顺序，文字却称D、E为任意两点。交换图①中的D、E仍有∠DAE＝45°，此时B、E、D、C依次共线且BD＞DE，必有BD²＋EC²＞DE²。结论需要明示点序。 |
| W3 | math-weekend-and-lesson-practice-20261012:lesson-practice:l06-knowledge-q2 | 解答需补证、纠错或独立核定 | 原题（1）至（3）列的是一次几何证明的三个步骤，只有前两步设空，第（3）步内容已完整给出。原解析另按第（3）问作答，需复核作用域提示与答案编号。 |
| W3 | math-weekend-and-lesson-practice-20261012:lesson-practice:l06-feedback-q4 | 解答需补证、纠错或独立核定 | 命题成立，但证明只覆盖P与角顶点O不重合的情形。若P＝O，两边距离均为0，垂足D、E与O重合，原解析中的两个三角形退化，需补此情形。 |
| W3 | new-bank-20261116:pdf-01:review:q1 | 其他待人工归类 | ③称给出的已知条件必须含一组对应边相等。反例为两个等边三角形的周长均为12，由此可推出它们均边长4而全等，题设无需直接给出对应边相等。按“给出”的字面义选A，若允许推得等边才可选原答D。 |
| W3 | math-weekend-and-lesson-practice-20261012:lesson-practice:l02-basic-q7 | 解答需补证、纠错或独立核定 | 题干写D、E分别在AB、AC上，未限定内点。取AB＝AC＝2，D＝E＝A，则AD＝AE＝0且BD＝CE＝2，原证明中△ABE与△ACD退化，不能用SAS；需限定点位或补证端点。 |
| W3 | math-weekend-and-lesson-practice-20261012:lesson-practice:l02-core-q15 | 其他待人工归类 | 题干允许E在BC端点。取C(0,0)、A(0,1)、B(−1,0)、E＝C，则AE即AC，C到AE的垂足F就是C，射线CF无定义，无法按题干延长CF确定D。应限定E≠C。 |
| W3 | math-weekend-and-lesson-practice-20261012:lesson-practice:l03-core-q11 | 其他待人工归类 | 条件只写“∠B=∠C”，原图B、C处各有三条射线且未标角。原解需要∠ABE=∠ACD。若按△ABC的底角理解，取AB=AC=6、BD=2、CE=3即满足已知而BD≠CE。 |
| W3 | math-weekend-and-lesson-practice-20261012:lesson-practice:l05-advanced-q7 | 解答需补证、纠错或独立核定 | 第一页的(1)(2)(3)是给定的作图步骤，第二页才有唯一的求角任务，答案10°或55°与两种位置相符。自动作用域把步骤识别为三问，按真实题面保留整题，需复核分问标记。 |
| W3 | math-weekend-and-lesson-practice-20261012:lesson-practice:l05-advanced-q9 | 其他待人工归类 | 输入题型登记为选择题，但正文实际要求证明两对三角形全等，没有候选项。两问的证明可成立，需复核题型元数据。 |
| W3 | math-weekend-and-lesson-practice-20261012:lesson-practice:l01-advanced-q7 | 其他待人工归类 | 通常图形下可保证原解所列四对，但条件未排除等边三角形。若ABC等边，F为重心且AF=BF=CF，图中的△ABF、△ACF、△BCF两两全等，实际对数超过四；若题意是统计必然全等的对数，需明确。 |
| W3 | math-weekend-and-lesson-practice-20261012:lesson-practice:l06-advanced-q10 | 其他待人工归类 | 周长13的三角形面积至多为169√3/36≈8.131（等边时取得），小于题给面积13。面积公式形式上解得OD=2，但给定的三角形不存在。 |
| W3 | math-weekend-and-lesson-practice-20261012:lesson-practice:l07-core-q11 | 定量过约束或不可实现 | 第（3）问数据不相容。由AB＝7、AD＝4、角BAD＝100°可得BD≈8.6443、角BDA≈52.8899°。结合第（1）问的角CAD＝40°，由正弦定理得CD≈11.5258、三角形ADC面积≈18.3831，与所给8、15均冲突。 |
| W3 | math-weekend-and-lesson-practice-20261012:lesson-practice:l09-comprehensive-q14 | 其他待人工归类 | 源题 question_type 误登记为“选择题”，但正文实为无候选项的两问几何证明题（求证：(1) AP=QA；(2) AP⊥AQ），需复核题型元数据。 / 题干“在线段 BE 上截取 BP=AC”未限定△ABC为锐角三角形且 BE≥AC：当∠BAC=90°且 AB=AC 时垂足 E=F=A 导致 P=Q=A 退化、第（2）问 AP⊥AQ 不成立；当 BE&lt;AC（如等边三角形）时线段 BE 上不存在满足 BP=AC 的点 P。 |
| W3 | math-weekend-and-lesson-practice-20261012:lesson-practice:l10-choice-q4 | 其他待人工归类 | 由面积20和底AB＝10得DE＝4，角平分线等距给出CD＝4。由BD/CD＝AB/AC＞1得BC＞8，故AC＜6。再代回可得BD＝40/AC＞20/3，故BC＝BD＋4＞10，与AB是长10的斜边矛盾。 |
| W3 | new-bank-20261116:pdf-01:review:q6 | 其他待人工归类 | 设AB＝x、AC＝y，则x＋y＝13，60°角的余弦定理给出49＝169−3xy，这两边长为8和5。角平分线定理给出AE/AD＝(x＋7)/(y＋7)，只能是5/4或4/5。与题给4/3冲突，原解的24/7无法在该图中实现。 |
| W4 | course:g8-semester1-week9-20261026:week9-q22 | 解答需补证、纠错或独立核定 | 原题共三问，第（2）问下的①②③是供选填的三个候选项序号而非三个子问；自动作用域将①②③误识别为第（2）问·①至第（2）问·③。按真实题面保留第（1）问至第（3）问，三问解答均正确，需复核分问标记。 |
| W4 | math-weekend-and-lesson-practice-20261012:weekend-homework:q3 | 其他待人工归类 | 源题定量条件过定矛盾：由PB=CD=1.8米、∠APB=74°、∠CPD=16°唯一确定CP=AB=1.8×tan74°≈6.28米、BC≈8.08米，与题给BC=17.4米矛盾（若按CP=15.6米则∠CPD=arctan(1.8/15.6)≈6.58°≠16°）。形式ASA推演与原答A（15.6米）符合命题预期，需复核源题数值。 |
| W4 | math-weekend-and-lesson-practice-20261012:weekend-homework:q5 | 其他待人工归类 | 题页仅有一道单选题，选项中的（1）至（4）是配图模具碎片编号；自动作用域将选项中的（1）（2）误识别为两小问。按真实题面保留整题，原答D与题图相符，需复核分问标记。 |
| W4 | math-weekend-and-lesson-practice-20261012:weekend-homework:w2-q12 | 定量过约束或不可实现 | 源题定量矛盾：按中线与角平分线到两边等距的面积比可算得AB=6，但当AB=6、AC=3时，三角形ABC在欧氏平面中的最大面积仅为(1/2)×6×3=9，小于题设面积18（需sin∠A=2&gt;1），几何图形不可实现。 |
| W4 | math-weekend-and-lesson-practice-20261012:weekend-homework:week5-q8 | 其他待人工归类 | 源题数值存在欧氏几何定量矛盾：在Rt△ABC（∠ACB=90°）中斜边AB=5、AD平分∠CAB交BC于D，设∠CAB=θ∈(0,π/2)，则CD=5cosθ·tan(θ/2)的最大值为5×((√5−1)/2)^(5/2)≈1.5014&lt;2（且任意BD&gt;DE=2均导致BC²+AC²&gt;25），故CD=2与AB=5无法构成真实直角三角形，题干参数需人工修订。 |
| W4 | math-weekend-and-lesson-practice-20261012:weekend-homework:week5-q22 | 定量过约束或不可实现 | 第（2）问数值存在欧氏几何定量矛盾：D为△ABC内心且内切圆半径r=DE=DF=DG=2，任意三角形均满足∠ADC=90°+∠B/2&gt;90°，故AC=r(cot(A/2)+cot(C/2))严格大于2r=4（因A/2+C/2&lt;90°致cot(A/2)cot(C/2)&gt;1），不可能同时满足DE=2与AC=4，第（2）问参数需人工修订。 |
| W4 | math-weekend-and-lesson-practice-20261012:weekend-homework:week7-q11 | 解答需补证、纠错或独立核定 | 源题文字与原图矛盾：题干写“点 D 在 AC 上”，但批准原图及解答中点 D 实际位于 AB 边上（若 D 在 AC 上且 AD=CD，则不能由等腰外角方程推出∠A=(180/7)°），需核校勘误题干为“点 D 在 AB 上”。 |
| W4 | math-weekend-and-lesson-practice-20261012:weekend-homework:week7-q23 | 其他待人工归类 | 题干跨页条件倒置：“点D在x轴上、连接CE交y轴于点F”被错排至第（3）问，导致第（2）问符号F未定义，且缺少点D在x轴前提时线段CE中点落在y轴上的结论不成立，需人工将上述前提前移至公共题干或第（2）问。 |
| W4 | course:grade8-weekend-week08:week8-q16 | 印刷、OCR 或排版错漏 | 源题题干存在明显印刷笔误：写为“AC=10，BC−CA=4”，按字面仅得BC=14而未约束AB，导致AE及△ACD最大面积均无法唯一确定；标准解析已注明题中CA实为BA（即BC−AB=4，与第9周同源题Q1279一致），需人工核对并修正原题干。 |
| W4 | course:grade8-weekend-week08:week8-q23 | 分问或校验解析异常 | 原题第（3）问为从①②两个候选结论中择一求值的单一小问，原解析写“结论②正确（结论①的值随点 P 运动而变化）”，因“结论”前缀被原生作用域解析器跳过而题干“结论：”未被跳过，自动作用域误把①②拆为子问导致原生校验与原解析分问标记冲突；数学解答（AD+BP=8）本身正确无误，按真实三问及原答案保留供复核。 |
| W4 | pdf:be3a253f7f0c:q24 | 其他待人工归类 | 题干漏定动点范围：未限制AE≤CE（即0&lt;n≤30）；当30&lt;n&lt;60时点E、F仍在边AC、BC上，但点P翻折至∠ABC内部致PQ&lt;QB，原解第（3）问在线段PQ上截取QM=QB失效且真实结论变为PQ=b−a而非a+b，需人工补全限定条件或补充分类分支。 |
| W5 | math-weekend-and-lesson-practice-20261012:lesson-practice:ch16-l03-s2-q2 | 印刷、OCR 或排版错漏 | 选项转录存在明显拼错：题干为“计算−3a²·a³的结果”，选项A为−3a⁵（唯一正确），但选项B、C、D（2a³b⁵、−2a³b⁵c、−2a³b⁵）均含题干未出现的字母b、c及系数±2，疑似混入其他题目的选项，需人工核对源题选项。 |
| W5 | math-weekend-and-lesson-practice-20261012:lesson-practice:ch16-l05-s4-q10 | 其他待人工归类 | 源题条件在实数范围内无解（定量矛盾）：由a−b=3、ab=−4可得(a+b)²=(a−b)²+4ab=9−16=−7&lt;0（等价于二次方程b²+3b+4=0判别式Δ=−7&lt;0），不存在满足条件的实数a、b；原解仅做形式代数代入ab−2(a−b)−4=−14，需复核修改数值。 |
| W5 | math-weekend-and-lesson-practice-20261012:lesson-practice:ch16-l05-s4-q11 | 其他待人工归类 | 源题第二空代入值导致原几何图形退化：原长方形宽为(2x−4)cm，须满足x&gt;2才构成长方形；题设取x=2时原长方形宽为0cm，几何意义失效，原解仅形式代入多项式12x−3得21cm²，需修订x的取值（如x&gt;2）。 |
| W5 | math-weekend-and-lesson-practice-20261012:lesson-practice:ch16-l07-s1-q2 | 知识卡或无作答任务 | 题面仅陈述平方差公式的结构特征，没有待填空格或作答指令，题型却标为“填空题”，原答案仅填“略”并做文字解释；需核对这是知识梳理还是误录为练习题。 |
| W5 | math-weekend-and-lesson-practice-20261012:lesson-practice:ch16-l08-s1-q2 | 知识卡或无作答任务 | 题面仅陈述完全平方公式的结构特征，没有待填空格或作答指令，题型却标为“填空题”，原答案亦注明“本题为概念梳理，无须填空”；需核对是否应剔除或补充填空位。 |
| W5 | math-weekend-and-lesson-practice-20261012:lesson-practice:ch16-l09-s2-q5 | 解答需补证、纠错或独立核定 | 元数据题型为填空题，但源题HTML无&lt;span class='blank'&gt;或空位槽，题面呈无空位简算解答题设问（待人工核对题型并统一answer-key）。 |
| W5 | math-weekend-and-lesson-practice-20261012:lesson-practice:ch16-l11-s1-q3 | 印刷、OCR 或排版错漏 | 第（1）小题 p^x·p^6=p^(2x) 仅限 p≠0 且 p≠1 而漏排 p≠−1（当 p=−1 时任意偶整数 x 均成立，原解析唯一解 x=6 在 p=−1 时失效）；另题首粘连序号 3。 |
| W5 | math-weekend-and-lesson-practice-20261012:lesson-practice:ch16-l13-s4-q1 | 印刷、OCR 或排版错漏 | 源题第2个示例等式存在明显印刷/转录硬错：题面写为“2²+6²+2³=7²”（左边为4+36+8=48≠49），按第（1）（3）问通项规律n²+[n(n+1)]²+(n+1)²=(n²+n+1)²，第三项应为3²而非2³；原解析直接按3²作答未指明题面错印，需勘误源题。 |
| W5 | course:supp-multiplication-formulas-163:supp-sd-knowledge-q2 | 知识卡或无作答任务 | 题面仅分条陈述平方差公式左、右两边的结构特点，没有待填空格或提问指令，题型标为“待判断”；其中的（1）（2）是结构说明分条而非两道子问，自动作用域误拆为第（1）问、第（2）问，需核对是否为知识卡片误入题库并复核分问标记。 |
| W5 | course:supp-multiplication-formulas-163:supp-topic-flex-type2-qtechniques | 知识卡或无作答任务 | 源题题型标为“待判断”，正文为“乘法公式的变形技巧”知识清单，三组公式均已完整给出，无设问词或待填空格；三组内均重复出现(1)(2)(3)导致自动作用域仅提取为第（1）问至第（3）问，需人工核定是否应作为非题目素材移除或改写为设问。 |
| W5 | course:supp-multiplication-formulas-163:supp-topic-calc-practice-q1 | 印刷、OCR 或排版错漏 | 源题第2页第3小题题号错印为“(4)”（全文题号依次为(1)、(2)、(4)、(4)、(5)、(6)，缺失“(3)”），导致自动作用域仅识别出第（1）问与第（2）问，与解析中完整解答（1）至（6）六小题不一致，需修正源题题号。 |
| W5 | math-weekend-and-lesson-practice-20261012:lesson-practice:ch16-l13-s1-q4 | 印刷、OCR 或排版错漏 | 源题选择题四个选项(A)(B)(C)(D)未用选项结构标签包裹而粘连写入MathML正文，且选项(A)错印为“(A)(a+b)=a²−ab”（疑漏掉首因子a并误印加号）；选项(D)(a+b)(a−b)=a²−b²与原图及答案D仍唯一匹配，需复核修订源题选项排版与(A)项错印。 |
| W5 | course:supp-multiplication-formulas-163:supp-sd-basic-k1-q1 | 分问或校验解析异常 | 原题共两问，第（1）问正文“设图①②中阴影部分的面积分别为S₁,S₂”中的“②”是配图编号而非子问；自动作用域误将其识别为“第（1）问·②”。按真实题面保留第（1）问与第（2）问，两问解答均正确，需复核分问标记。 |
| W6 | math-weekend-and-lesson-practice-20261012:lesson-practice:ch18-l02-s2-q4 | 印刷、OCR 或排版错漏 | 源题第（1）小题存在公式转录错误：题干要求使分子、分母不含负号，但式子已转录为 −5/(2x)（负号已在分数线前而非分子 −5 或分母 −2x 中），导致作答退化为恒等抄写 −5/(2x)=−5/(2x)，与原解析“将负号移至分式本身前面”的说明不符，需核对原题修正负号位置。 |
| W6 | math-weekend-and-lesson-practice-20261012:lesson-practice:ch18-l02-s2-q5 | 印刷、OCR 或排版错漏 | 源题两道算式均存在严重 OCR 公式转录错误：（1）分子将 −1/2·b 错录为 (−)^1−b，分母将 1/9·b 错录为 12/9·b；（2）分子将 2/3·y 错录为含乱入汉字的 2项/3·y。原解析按推测原式 (1/6·a−1/2·b)/(1/3·a+1/9·b) 与 (x+2/3·y)/(1/3·x+1/2·y) 求解，与现题面不符，需人工勘误源题算式。 |
| W6 | math-weekend-and-lesson-practice-20261012:lesson-practice:ch18-l02-s3-q1 | 印刷、OCR 或排版错漏 | 源题正确选项 D 存在明显公式转录错误：原式 (0.5a)/(0.5b)=a/b 中的两个小数点脱落为整个分式外侧的上下标点，转录为 ((05a)/(05b))^(.)_. = a/b，导致题面算式失真，需勘误选项 D 的 MathML。 |
| W6 | math-weekend-and-lesson-practice-20261012:lesson-practice:ch18-l02-s3-q5 | 印刷、OCR 或排版错漏 | 源题第（2）小题存在明显公式转录错误：原式 (0.03x−0.5y²)/(−0.2x²+y) 中的三个小数点脱落为分式外侧堆叠的上下标点，转录为 (((003x−05y²)/(−02x²+y))^(.)_.)^(.)，与原解析使用的 0.03、0.5、−0.2 不一致，需勘误源题 MathML。 |
| W6 | math-weekend-and-lesson-practice-20261012:lesson-practice:ch18-l02-s4-q13 | 印刷、OCR 或排版错漏 | 源题分母首项系数转录为异常未约整数分数 (12/2)a（即 6a）；结合同课时 ch18-l02-s2-q5 将 1/9 错录为 12/9 的同源 OCR 瑕疵，高度疑似将原题 (1/2)a 错录为 (12/2)a（同乘倍数随之由 6 变为 3）。原解虽按字面 12/2=6 化简自洽，仍需核对原纸质题面勘误。 |
| W6 | math-weekend-and-lesson-practice-20261012:lesson-practice:ch18-l03-s1-q1 | 印刷、OCR 或排版错漏 | 源题第（1）小题填空位排版错位：第一个空格 &lt;span class="blank"&gt; 脱离正文“把一个分式的分子与分母的___约去”，掉到分号后的独立段落，导致题干出现残缺病句“把一个分式的分子与分母的约去”，需修正源题空格位置。 |
| W6 | math-weekend-and-lesson-practice-20261012:lesson-practice:ch18-l03-s2-q4 | 题型元数据误标 | 题型元数据误标：题面为单行填空式“[2025湖南]约分: x³y/xy = ___.”（含填空下划线 &lt;span class="blank"&gt;，与同结构各节 s2-q4 均为填空题一致），但 question_type 误标为“解答题”且原答案缺少 &lt;div class="answer-key"&gt;，需核对修正题型并补齐答案键。 |
| W6 | math-weekend-and-lesson-practice-20261012:lesson-practice:ch18-l05-s4-q10 | 题型元数据误标 | 题型元数据误标：题干包含两问，第（1）问为 4 处填空纠错，第（2）问明确要求“请你写出此题正确的解答过程”，属于带填空子问的综合解答题，但 question_type 误标为“填空题”，导致 &lt;div class="answer-key"&gt; 仅覆盖第（1）问而无法涵盖第（2）问完整过程，建议将题型复核改为“解答题”。 |
| W6 | math-weekend-and-lesson-practice-20261012:lesson-practice:ch18-l11-s1-q2 | 知识卡或无作答任务 | 非习题知识卡片/漏挖空：原题标为“填空题”，但题干为完整陈述句，已直接印出答案词“所列分式方程的解”和“符合实际意义”，无任何&lt;span class="blank"&gt;填空位，无法直接作为习题作答。 |
| W6 | math-weekend-and-lesson-practice-20261012:lesson-practice:ch18-l11-s2-q3 | 题型元数据误标 | 元数据题型误标：题干末为“根据题意列方程为____.”并含1处&lt;span class="blank"&gt;填空位，实为只列方程的填空题，但源库误标为“解答题”且answer_html缺失&lt;div class="answer-key"&gt;；所列方程30/x-36/(1.5x)=10本身正确。 |
| W6 | math-weekend-and-lesson-practice-20261012:lesson-practice:ch18-l11-s3-q1 | 印刷、OCR 或排版错漏 | 算式印刷/OCR错印导致选项无正解：C项右端应为1/1.2，但原题MathML错写为&lt;msub&gt;&lt;mfrac&gt;&lt;mrow&gt;&lt;mn&gt;1&lt;/mn&gt;&lt;/mrow&gt;&lt;mrow&gt;&lt;mn&gt;1&lt;/mn&gt;&lt;mn&gt;2&lt;/mn&gt;&lt;/mrow&gt;&lt;/mfrac&gt;&lt;mtext&gt;.&lt;/mtext&gt;&lt;/msub&gt;（即1/12带下标点），导致四个选项均不等于1/x+1/(x-2)=1/1.2，与答案解析不符。 |
| W6 | math-weekend-and-lesson-practice-20261012:lesson-practice:ch18-l13-s2-q4 | 印刷、OCR 或排版错漏 | 源题MathML算式印刷/转录错印：原分式(-0.2x-1)/(-0.3x+0.5)的三个小数点丢失并误嵌为分式外层的三层上下标点，呈现为(-02x-1)/(-03x+05)后附三处上下标点，需人工修复源题公式。 |
| W6 | math-weekend-and-lesson-practice-20261012:lesson-practice:ch18-l13-s3-q7 | 解答需补证、纠错或独立核定 | 题型元数据标为解答题，但题干末尾带有填空横线，缺少answer-key，与Q970/Q1119同源，待统一题型后恢复。 |
| W7 | new-bank-20261116:pdf-15:literacy:q15 | 印刷、OCR 或排版错漏 | 题干存在OCR错印或重复录入：省略号“⋯”后重复出现了第二行等式“1/(√2+√3)=...”，原题此处应为通项公式或后续项。 |
| W7 | new-bank-20261116:pdf-18:point1:q4 | 其他待人工归类 | 第（3）问源题所求(a-2025)²按字面虽可解得4100626²=16815133591876，但高度疑似经典题a-2025²录入误加括号，待核原卷。 |
| W7 | new-bank-20261116:pdf-40:solution:q18 | 印刷、OCR 或排版错漏 | 题干存在OCR/分页拼接重复，在第(2)问与第(3)问之间重复出现“（8分）计算：”。 |
| W7 | new-bank-20261116:pdf-40:solution:q21 | 印刷、OCR 或排版错漏 | 题干存在OCR/分页拼接重复，连续出现两遍“请利用分母有理化的化简方法解答下列问题：”。 |
| W7 | new-bank-20261116:pdf-16:activity:q1 | 印刷、OCR 或排版错漏 | 题干存在排版/OCR重复错印，第(1)问“部分A系列纸的规格如下表，将表补充完整.”在图号①前后重复出现，导致分问序号重复[1, 1, 2, 3]。 |

## 六、正式库只读指纹

| 字段 | 值 |
| --- | --- |
| path | D:\Lab\1\dev-runtime\test-data\workspace\bank.sqlite3 |
| size_bytes | 36298752 |
| mtime_ns | 1796443808416965800 |
| wal_exists | True |
| shm_exists | True |
| sha256 | 40c5cf92f3589555de08c1fef252356ba77f273fff45cdd7479c498a3defcfc1 |
| mtime_utc | 2026-12-05T04:10:08.416965800Z |
| unchanged_during_run | True |

统计运行前后核对主文件 SHA-256、大小、mtime 与 WAL/SHM 存在性。该证据覆盖本次统计运行。

## 附录 · 签收与交叉核验

| 波次 | 签收记录 | 累计题数 | 累计边数 | 审计文件 |
| --- | --- | --- | --- | --- |
| W1 | qa/v2_full_2160/waves/w1_ch15_ch17/audit/commit.json | 618 | 10203 | qa/v2_full_2160/waves/w1_ch15_ch17/audit/audit_answers_tikz.md / qa/v2_full_2160/waves/w1_ch15_ch17/audit/audit_classify_edges.md |
| W2 | qa/v2_full_2160/waves/w2_ch20_ch21/audit/commit.json | 822 | 12483 | qa/v2_full_2160/waves/w2_ch20_ch21/audit/audit_answers_tikz.md / qa/v2_full_2160/waves/w2_ch20_ch21/audit/audit_classify_edges.md |
| W3 | qa/v2_full_2160/waves/w3_ch14/audit/commit.json | 1019 | 14691 | qa/v2_full_2160/waves/w3_ch14/audit/audit_answers_tikz.md / qa/v2_full_2160/waves/w3_ch14/audit/audit_classify_edges.md |
| W4 | qa/v2_full_2160/waves/w4_weekend/audit/commit.json | 1279 | 17707 | qa/v2_full_2160/waves/w4_weekend/audit/audit_answers_tikz.md / qa/v2_full_2160/waves/w4_weekend/audit/audit_classify_edges.md |
| W5 | qa/v2_full_2160/waves/w5_ch16/audit/commit.json | 1635 | 21847 | qa/v2_full_2160/waves/w5_ch16/audit/audit_answers_tikz.md / qa/v2_full_2160/waves/w5_ch16/audit/audit_classify_edges.md / qa/v2_full_2160/waves/w5_ch16/audit/closure_patch.json |
| W6 | qa/v2_full_2160/waves/w6_ch18/audit/commit.json | 1934 | 25291 | qa/v2_full_2160/waves/w6_ch18/audit/audit_web_carbon.md / qa/v2_full_2160/waves/w6_ch18/audit/structural_preflight.json / qa/v2_full_2160/waves/w6_ch18/audit/web_carbon_blind_audit.json / qa/v2_full_2160/waves/w6_ch18/audit/closure_patch.json |
| W7 | qa/v2_full_2160/waves/w7_ch19/audit/commit.json | 2160 | 27943 | qa/v2_full_2160/waves/w7_ch19/audit/audit_web_carbon.md / qa/v2_full_2160/waves/w7_ch19/audit/structural_preflight.json / qa/v2_full_2160/waves/w7_ch19/audit/web_carbon_blind_audit.json / qa/v2_full_2160/waves/w7_ch19/audit/closure_patch.json |

| S7 签收记录 | 题数 | 前序边 | 新增边 | 总边 |
| --- | --- | --- | --- | --- |
| qa/v2_full_2160/global_backfill/global_commit.json | 2160 | 27943 | 5756 | 33699 |

- 签收计数交叉核验未发现差异。

| 输入文件 | SHA-256 |
| --- | --- |
| content/retrieval.models.seed.json | cbf1bcfb19820575d65d43e214b75b12419f4d5fcebb232c3ebd38e086920c4f |
| qa/v2_full_2160/global_backfill/global_commit.json | cc40bd17128f7856c393d972fe136ee1106c31059bfef582c5edb646a2b89e83 |
| qa/v2_full_2160/merged/baseline_492_sidecar.json | b543a8f87b55be07ee41c0bc4a507cc4a0bd50d77b5455c756455ad9db22ba73 |
| qa/v2_full_2160/merged/v2_merged_edges.json | aff48711229df4e31cb1d84d4f8fd538e654e9e01e7e6265cfa83b7aa47504bb |
| qa/v2_full_2160/merged/v2_merged_sidecar.json | 13dabe2412643c4b5131cf986c342980674601358fd9ab025d3705cd079dba07 |
| qa/v2_full_2160/pipeline/lint_edges.py | c90a50c35e83a0be7b3fbe53fe91d75f3f4f777a9cce296bf2e14ac4df7df9ad |
| qa/v2_full_2160/waves/w1_ch15_ch17/audit/commit.json | 41c42cc8090c623872c3ab80a3cea23385cb03ac29fe80008e09ee72063ca6f7 |
| qa/v2_full_2160/waves/w1_ch15_ch17/selected.json | 14c6b1e3898d59774b59e6ed6cafa17da2b29f3569e686cec1d43cd5d8d56c5e |
| qa/v2_full_2160/waves/w2_ch20_ch21/audit/commit.json | 30a22e7c2b0420125f4d8f47ea7f4b9ab7490fb06709477d9a4bd6ea7d404aea |
| qa/v2_full_2160/waves/w2_ch20_ch21/selected.json | 2a0c3ae6e46bb0f41707586fe3c77e749de5a63cee1b4cf78aa319a58d35f53c |
| qa/v2_full_2160/waves/w3_ch14/audit/commit.json | a48b2a18276af4479c12e7fc4952e228c9ec4639157757c2b647f16b7a1534d0 |
| qa/v2_full_2160/waves/w3_ch14/selected.json | b84570535b1e8a442b80515f29826771cbccecf309b97f04bd1346c47a3f55e2 |
| qa/v2_full_2160/waves/w4_weekend/audit/commit.json | e64f66964a6f436d336643c1ff2be9b8b4dc36b5f6b8cfe8ca7cd752c4fdc367 |
| qa/v2_full_2160/waves/w4_weekend/selected.json | ed4b440708d7da583d3def05a9b503cea7d98bf0d2abd5b013dbac3ee950505a |
| qa/v2_full_2160/waves/w5_ch16/audit/commit.json | c726f2496e5c5604056174b88884841b3d9a57489f6019ab5bad1f518a3dd91a |
| qa/v2_full_2160/waves/w5_ch16/selected.json | 181aa1de8aaf231e1625ca0d1af4527e4ba74453cbaff4594fea4e478c950cd4 |
| qa/v2_full_2160/waves/w6_ch18/audit/commit.json | 7ad02ea07fb19e338425b49071605fef5df0907116ee5bf65be97b1593c71407 |
| qa/v2_full_2160/waves/w6_ch18/selected.json | 9e16dfc41db67fd9eb7713fc4233f3262118f0e02d739adc07c7db18fd6f9a7b |
| qa/v2_full_2160/waves/w7_ch19/audit/commit.json | f75655e3631e25510a2c2359cc04a5576b9d8fa1b6f362d94d35d59e947003eb |
| qa/v2_full_2160/waves/w7_ch19/selected.json | 58dc4d4c436d2137fbea2fb6826ec1886557b35925731ec211378b8abaa7724a |

