"""Prints whether "Never ask" was on, and sets it. python -I never_ask.py <skyjet.db> True|False"""
import json, pathlib, sqlite3, sys
# Never makes the file: an empty one would look like the user's.
db = sqlite3.connect(pathlib.Path(sys.argv[1]).absolute().as_uri() + "?mode=rw", uri=True)
s = json.loads(db.execute("SELECT json FROM settings WHERE id = 1").fetchone()[0])
print(s["allow_all"])
s["allow_all"] = sys.argv[2] == "True"
db.execute("UPDATE settings SET json = ? WHERE id = 1", [json.dumps(s, ensure_ascii=False)])
db.commit()
