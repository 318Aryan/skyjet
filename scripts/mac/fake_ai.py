"""Stands in for a program with a model on this Mac (Ollama). It knows one task, and asks for its steps one after the other.
Everything it asks for goes through Skyjet's own tools, rules and approvals. Used by whole.sh only."""
import json, re, sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

FOLDER, FILE = sys.argv[1], sys.argv[1] + '/rain.txt'
STEPS = [
    {'goal': 'Rain note', 'actions': [{'kind': 'launch_app', 'name': 'TextEdit'}, {'kind': 'hotkey', 'keys': ['ctrl', 'n']}]},
    {'actions': [{'kind': 'type_text', 'text': 'It rains a lot in July.'}]},
    {'tool': 'highlight', 'button': 'typeface'},
    {'tool': 'wait', 'ms': 3000},
    {'actions': [{'kind': 'record', 'seconds': 2, 'monitor': 0}]},
    {'actions': [{'kind': 'create_folder', 'path': FOLDER}, {'kind': 'create_file', 'path': FILE, 'text': 'It rains a lot in July.'}]},
    {'actions': [{'kind': 'delete_path', 'path': FILE}]},
    {'actions': [{'kind': 'type_text', 'text': ' Really.'}]},
]

class Fake(BaseHTTPRequestHandler):
    def log_message(self, *_): pass
    def reply(self, body, kind='application/json'):
        self.send_response(200)
        self.send_header('Content-Type', kind)
        self.send_header('Content-Length', str(len(body)))
        self.end_headers()
        self.wfile.write(body)
    def do_GET(self):
        self.reply(json.dumps({'version': '0', 'models': [{'name': 'fake'}]}).encode())
    def do_POST(self):
        ask = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        if self.path == '/api/show': return self.reply(b'{"capabilities": ["tools"]}')
        if self.path != '/v1/chat/completions': return self.reply(b'{}')
        said = ask['messages']
        since = said[max(i for i, m in enumerate(said) if m['role'] == 'user'):]
        answers = [m['content'] for m in since if m['role'] == 'tool']
        print(json.dumps({'tools': len(ask.get('tools', [])), 'heard': since[0]['content'][:3000], 'answer': answers[-1:]}), flush=True)
        # Without tools it is the second look at a step.
        if not ask.get('tools'): delta = {'content': 'fits'}
        elif len(answers) < len(STEPS):
            step = dict(STEPS[len(answers)])
            name, button = step.pop('tool', 'act'), step.pop('button', None)
            # By its latest number.
            if button: step['marks'] = [{'element': int(n), 'shape': 'box'} for n in re.findall(rf'(\d+) button "{button}"', str(answers))[-1:]]
            delta = {'tool_calls': [{'index': 0, 'id': f'c{len(answers)}', 'type': 'function', 'function': {'name': name, 'arguments': json.dumps(step)}}]}
        else: delta = {'content': 'The note is written and the file is gone.'}
        self.reply(f'data: {json.dumps({"choices": [{"delta": delta}]})}\n\ndata: [DONE]\n\n'.encode(), 'text/event-stream')

ThreadingHTTPServer(('127.0.0.1', 11434), Fake).serve_forever()
