#!/usr/bin/env python3
"""过程文档声明计数解析（无正则，规避 Sonar S8786 的回溯型模式）。

`docs/guides/software-engineering-process.md` 的“当前证据”行形如：
    186 条 FR 定义、434 条任务、506 项 Check
本模块只取“N 条任务”与“M 项 Check”的 N／M，供 coherence 与 check_counts 共用。
"""

from __future__ import annotations


def _trailing_int(prefix: str) -> int | None:
    """取前缀末尾的连续数字；容忍中文顿号、逗号等标点紧邻数字。"""
    token = prefix.rstrip().rstrip("、,，;；:： ")
    start = len(token)
    while start > 0 and token[start - 1].isdigit():
        start -= 1
    if start == len(token):
        return None
    return int(token[start:])


def declared_task_check_counts(text: str) -> tuple[list[int], list[int]]:
    """返回 (任务数声明列表, Check 数声明列表)，按出现顺序。"""
    tasks: list[int] = []
    checks: list[int] = []
    for line in text.splitlines():
        if "条任务" in line:
            value = _trailing_int(line.partition("条任务")[0])
            if value is not None:
                tasks.append(value)
        if "项 Check" in line:
            value = _trailing_int(line.partition("项 Check")[0])
            if value is not None:
                checks.append(value)
    return tasks, checks
