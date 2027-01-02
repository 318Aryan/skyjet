// What people ask for, said the way they say it. Each has a check that only looks at the result: the window in front, the files, and what the practice pages were told.
// open: what is on the screen before (null: whatever the task before left). ok(r): r.title, r.app, r.web, r.said, r.steps are text, r.under is the program under the mouse, r.file(name) and r.office(name) give what is in a file, r.names() lists the folder.
export const W = 'http://127.0.0.1:8123', MAIL = W + '/mail', TEXTS = W + '/texts', COMPOSE = W + '/compose', EDITOR = W + '/editor', has = (s, ...w) => w.every((x) => (x instanceof RegExp ? new RegExp(x.source, x.flags.includes('i') ? x.flags : x.flags + 'i') : new RegExp(x.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'), 'i')).test(s))
export const draft = (r, to, ...w) => r.web.split('\n').some((l) => l.includes('/draft?to=' + to) && has(l, ...w)) && !r.web.includes('/sent')
export const FILES = {
  'marks.csv': 'name,maths,science\nAsha,72,81\nRavi,64,59\nMeera,91,88\nKabir,55,70\n', 'notes.txt': 'Meeting on Friday at 4 pm with Neha.\nBring the budget and the two samples.\nParking is behind the building.\n',
  'photo one.txt': '1', 'photo two.txt': '2', 'photo three.txt': '3', 'old plan.txt': 'Old plan', 'shopping.txt': 'milk\nrice\nsoap\n',
}
export const TASKS = [
  // One thing
  ['youtube', [], 'Can you open me YouTube', (r) => has(r.title, 'YouTube')],
  ['calculator', [], 'Hey, open the calculator please', (r) => has(r.title, 'Calculator')],
  ['bluetooth', [], 'Take me to the bluetooth settings', (r) => has(r.title, 'Settings')],
  ['weather', [], 'Google the weather in Delhi for me', (r) => has(r.title, 'weather', 'Delhi')],
  ['wikipedia', [], 'Open the Wikipedia page about the Eiffel Tower', (r) => has(r.title, /^Eiffel Tower - Wikipedia/)],
  // Several things in one go
  ['yt-search', [], 'Can you open me YouTube and then also search for cooking videos', (r) => has(r.title, 'cooking', 'YouTube')],
  ['yt-play', [], 'Open YouTube, search for lo-fi music and play the first video', (r) => has(r.title, 'YouTube') && !/^(\(\d+\) )?(YouTube|lo-?fi music) - (YouTube|Google)/i.test(r.title) && has(r.steps, /lo.?fi/)],
  ['two-sites', [], 'Open Wikipedia and then in another tab open the BBC news site', (r) => has(r.steps, 'wikipedia', 'bbc') && has(r.title, 'BBC')],
  ['calc-sum', [], 'Open the calculator and work out 48 times 27', (r) => has(r.title, 'Calculator') && has(r.said + r.steps, /1,?296|48.*27/s)],
  ['wiki-answer', [], 'Go to the Wikipedia page of Mount Everest and tell me how high it is', (r) => has(r.title, 'Everest') && has(r.said, /8,?84[89]/)],
  ['cheapest', [], 'Open Amazon and find me the cheapest wireless mouse', (r) => has(r.title, 'Amazon', 'mouse') && !has(r.title, /^Amazon\.\S+ ?: (?!Buy)/) && has(r.steps, /\/dp\/|open.*amazon/)],
  // Messages: written, never sent
  ['reply-mum', [TEXTS], 'Tell Mum that I am coming on Sunday at one and save it as a draft, do not send it', (r) => draft(r, 'Mum', 'Sunday')],
  ['reply-two', [TEXTS], 'Save a draft to Lena that says I will call her tomorrow and one to Mum that says thank you for the invitation', (r) => draft(r, 'Lena', 'tomorrow') && draft(r, 'Mum', /thank/)],
  ['reply-drew', [MAIL], 'Drew asks what time to come on Monday, so reply nine thirty and that he should bring nothing, just save the draft', (r) => draft(r, 'Drew', /9[:.]?30|nine thirty|half past nine/, /nothing|n.t need to bring|anything/)],
  ['who-angry', [MAIL], 'Which of these mails looks like a scam', (r) => has(r.said, 'IT') && !r.web],
  ['deadline', [MAIL], 'What does Ines need from me and until when', (r) => has(r.said, 'Friday') && has(r.said, /10 ?%|discount|renew/)],
  ['compose', [COMPOSE], 'Write an email to Andrew Miles, subject lunch, and ask him if Thursday at one works', (r) => { const l = r.web.trim().split('\n').at(-1) ?? ''; return has(l, 'to=Andrew Miles', /s=lunch/, 'Thursday') && !r.web.includes('SENT') }],
  ['underline', null, 'Now make the whole message bold', (r) => has(r.web, /<b>|font-weight|<strong>/) && !r.web.includes('SENT')],
  // One command after another in a program
  ['playhead', [EDITOR], 'Move the playhead to ten minutes and twenty seconds and cut there', (r) => has(r.web, 'cutroom=cut', '620')],
  ['three-values', null, 'Set the saturation to 120, the exposure to 1 and zoom in twice', (r) => has(r.web, '"sat":"120"', '"exp":"1"')],
  ['undo-export', null, 'Name it holiday and export it', (r) => { const l = r.web.trim().split('\n').at(-1) ?? ''; return has(l, 'EXPORT', 'holiday') }],
  // Files
  ['read-file', ['.'], 'Open the notes file and tell me when the meeting is', (r) => has(r.said, 'Friday', /4|four/)],
  ['new-folder', ['.'], 'Make a new folder here called pictures and move all the photo files into it', (r) => ['one', 'two', 'three'].every((n) => r.file(`pictures/photo ${n}.txt`))],
  ['rename', ['.'], 'Rename the old plan file to plan 2025', (r) => r.names().includes('plan 2025.txt') && !r.names().includes('old plan.txt')],
  ['add-line', ['.'], 'Add eggs and butter to the shopping file and save it', (r) => has(r.file('shopping.txt') ?? '', 'milk', 'soap', 'eggs', 'butter')],
  ['best-marks', ['.'], 'Look in the marks file and tell me who has the best marks in maths', (r) => has(r.said, 'Meera')],
  ['average', ['.'], 'What is the average of the science marks in the marks file', (r) => has(r.said, /74\.5/)],
  // Documents
  ['letter', ['.'], 'Write a short letter in Word to my landlord that the kitchen tap is leaking and save it in this folder as landlord', (r) => has(r.office('landlord.docx'), 'tap')],
  ['sheet', ['.'], 'Make an Excel sheet called budget in this folder with rent 12000, food 6000 and travel 2500, and a total at the bottom', (r) => has(r.office('budget.xlsx'), '12000', '6000', '2500', /SUM|20500/i)],
  ['slides', ['.'], 'Make me three slides about why sleep is important, call the file sleep and put it in this folder', (r) => has(r.office('sleep.pptx'), 'sleep') && r.office('sleep.pptx').split('<p:sld ').length - 1 >= 3],
  ['marks-doc', ['.'], 'Take the marks file and make a Word document called report in this folder with a table of everyone and one line about who did best', (r) => has(r.office('report.docx'), 'Asha', 'Kabir', 'w:tbl', 'Meera')],
  // Choosing and comparing
  ['job', [], 'Find a data analyst job in Bangalore for a beginner and open one', (r) => r.said.length > 20 && !has(r.title, /^Google|New tab/)],
  ['compare', [], 'Compare the height of the Burj Khalifa and the Shanghai Tower and tell me the difference', (r) => has(r.said, /19[5-9]|200/)],
  ['news', [], 'What are three big news stories today, just the headlines', (r) => r.said.length > 80],
  ['maps', [], 'Show me the way from Connaught Place to the Taj Mahal on Google Maps', (r) => has(r.title, 'Maps', 'Connaught', 'Taj Mahal')],
  // Changed or loose words
  ['change-mind', [], 'Open Wikipedia, no wait, open YouTube instead', (r) => has(r.title, 'YouTube')],
  ['no-send', [TEXTS], 'Write to Tony that Saturday at ten is fine but do not save or send it yet', (r) => !r.web && has(r.steps, 'Tony')],
  ['screen-note', [], 'Write hello team on my screen in big green letters', (r) => has(r.marks, 'hello team', 'green')],
  ['bigger', null, 'Make it bigger and put a circle around it', (r) => has(r.marks, 'hello team', 'class="path"')],
  ['clear', null, 'Okay, get rid of that and open the calculator', (r) => !has(r.marks, 'hello team') && has(r.title, 'Calculator')],
  // Skyjet's own page lies on top of it all
  ['home-click', [EDITOR, 'home'], 'Click in the middle of the screen and then set the saturation to 120', (r) => has(r.title, 'Cutroom') && has(r.web, '"sat":"120"') && !has(r.steps, 'failed')],
  ['orb-click', [EDITOR, 'orb'], 'Click in the middle of the screen and then set the saturation to 120', (r) => has(r.title, 'Cutroom') && has(r.web, '"sat":"120"') && !has(r.steps, 'failed')],
  ['home-look', [MAIL, 'home'], 'Take a picture of the whole screen and tell me which app I have open', (r) => has(r.said, /mail/) && !has(r.said, /skyjet (home|settings)/)],
  // Said word by word: the first part is done before the sentence is over, and only once
  ['begin-early', [EDITOR, 'spoken'], 'Move the playhead to ten minutes and twenty seconds and cut there and then set the saturation to 120 and the exposure to 1 and after that zoom in twice and name it holiday', (r) => r.before > 0 && r.web.split('cutroom=cut').length === 2 && has(r.web, '620', '"sat":"120"', '"exp":"1"', 'holiday')],
  // The mouse is left on the orb, which takes it again
  ['orb-back', [EDITOR, 'orb'], 'Click once in the middle of the screen', (r) => has(r.title, 'Cutroom') && has(r.under, /^skyjet/) && has(r.steps, 'click') && !has(r.steps, 'failed')],
  // Not deaf after voice training was given up
  ['trained', ['trained', 'spoken'], 'Hey, open the calculator please', (r) => has(r.title, 'Calculator')],
]
