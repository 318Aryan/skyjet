"""Prints whether "Never ask" was on, and sets it. python -I never_ask.py <skyfall.db> True|False"""
import json, sqlite3, sys
db = sqlite3.connect(sys.argv[1])
s = json.loads(db.execute("SELECT json FROM settings WHERE id = 1").fetchone()[0])
print(s["allow_all"])
s["allow_all"] = sys.argv[2] == "True"
db.execute("UPDATE settings SET json = ? WHERE id = 1", [json.dumps(s, ensure_ascii=False)])
db.commit()
