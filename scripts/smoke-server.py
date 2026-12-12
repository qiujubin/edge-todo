# -*- coding: utf-8 -*-
"""边芽服务端冒烟测试：完整走一遍 建任务→划掉→撤销→延期→流水→清除"""
import json
import os
import sys
import urllib.request

TOKEN_FILE = os.environ.get(
    "EDGE_TOKEN_FILE",
    r"C:/Users/Jubin/AppData/Local/Temp/edge-server-test/token.txt",
)
BASE = os.environ.get("EDGE_BASE", "http://127.0.0.1:8540")
TOKEN = open(TOKEN_FILE).read().strip()


def req(method, path, body=None):
    r = urllib.request.Request(
        BASE + path,
        method=method,
        data=json.dumps(body).encode("utf-8") if body is not None else None,
        headers={
            "Authorization": "Bearer " + TOKEN,
            "Content-Type": "application/json",
        },
    )
    return json.load(urllib.request.urlopen(r, timeout=10))


def item(v, title):
    for it in v["items"]:
        if it["title"] == title:
            return it
    raise AssertionError("找不到任务: " + title)


print("ping:", json.dumps(req("GET", "/api/ping")))

# 建：每日 / 一次性过期 / 流水
v = req("POST", "/api/tasks", {"kind": "daily", "title": "冒烟每日", "daily_due_time": "22:00"})
it = item(v, "冒烟每日")
print("建每日: id=%s group=%s badges_due=%s" % (it["id"], it["group"], it["dueAt"]))

v = req("POST", "/api/tasks", {"kind": "once", "title": "冒烟一次性", "deadline": "2026-01-01T09:00"})
it = item(v, "冒烟一次性")
print("建一次性(过期): group=%s overdue=%s" % (it["group"], it["overdue"]))

v = req("POST", "/api/tasks", {"kind": "log", "title": "冒烟流水"})
print("建流水: group=%s" % item(v, "冒烟流水")["group"])

# 划掉每日 → 撤销
v = req("POST", "/api/tasks/%d/complete" % item(v, "冒烟每日")["id"], {"done": True})
print("划掉每日: completed=%s group=%s" % (item(v, "冒烟每日")["completed"], item(v, "冒烟每日")["group"]))
v = req("POST", "/api/tasks/%d/complete" % item(v, "冒烟每日")["id"], {"done": False})
print("撤销: completed=%s" % item(v, "冒烟每日")["completed"])

# 过期一次性延期 → 应跳到明天
v = req("POST", "/api/tasks/%d/postpone" % item(v, "冒烟一次性")["id"])
it = item(v, "冒烟一次性")
print("过期任务延期: group=%s dueAt=%s" % (it["group"], it["dueAt"]))

# 流水记一笔
v = req("POST", "/api/tasks/%d/log" % item(v, "冒烟流水")["id"], {"note": "第一条"})
it = item(v, "冒烟流水")
print("流水记一笔: 今日=%s 累计=%s" % (it["logToday"], it["logTotal"]))

# 清除已完成（当前无 done，验证不炸）
v = req("POST", "/api/done/clear", {})
print("清除后任务数:", len(v["items"]), "urgent:", v["urgent"])

print("SMOKE-ALL-OK")
