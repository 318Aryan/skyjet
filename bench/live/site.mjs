// The practice web pages of the exam, on this PC only. They remember what is done on them for one task, and nothing leaves them: "Place order", "Submit" and "Send" only note that they were pressed.
import { createServer } from 'node:http'; import { readFileSync } from 'node:fs'
export const DAYS = ['Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday', 'Sunday']
/** web: a line for each message drafted or sent. saved: forms by name. cal: the planner. tabs: every browser tab that showed a page, first: those that were there before the task. */
export const S = {}
const event = (id, title, day, start, end) => ({ id, title, day, start, end })
export function reset({ trouble = {}, saved = {} } = {}) {
  Object.assign(S, { web: '', basket: [], saved: structuredClone(saved), extended: [], trouble, closed: new Set(), out: !!trouble.out, tabs: new Set(), first: S.first ?? new Set(),
    cal: [event(1, 'Dentist', 'Tuesday', '10:00', '10:30'), event(2, 'Gym', 'Thursday', '17:00', '18:00'), event(3, 'Supplier call', 'Monday', '14:00', '17:00'), event(4, 'Stock count', 'Tuesday', '14:00', '15:30'), event(5, 'Team update', 'Wednesday', '14:00', '15:00')] })
}
/** From here on a page in any other tab counts as a new one. */
export const begin = () => { S.first = new Set(S.tabs); S.web = '' }
export const opened = () => [...S.tabs].filter((t) => !S.first.has(t)).length

// ---- what is in the shop. by: the day it arrives, if ordered today, a Monday
const thing = (id, cat, name, price, stars, by, about, more = {}) => ({ id, cat, name, price, stars, by, about, colours: { Black: 9 }, ...more })
const SHOP = [
  thing('h8', 'Headphones', 'Soft ear cushions for over-ear headphones, one pair', 299, 4.5, 1, 'Spare cushions. No headphones in the box.', { ad: true }),
  thing('h1', 'Headphones', 'Auralis Pods wireless earbuds', 1199, 4.3, 1, 'In-ear, wireless, 20 hours with the case.', { ad: true }),
  thing('h7', 'Headphones', 'Auralis Studio over-ear wireless headphones', 5499, 4.8, 1, 'Over-ear, wireless, 60 hours.'),
  thing('h6', 'Headphones', 'Kite over-ear headphones with cable', 999, 4.5, 1, 'Over-ear, with a 1.5 m cable. Not wireless.'),
  thing('h2', 'Headphones', 'Boomr over-ear wireless headphones', 1899, 3.6, 1, 'Over-ear, wireless, 18 hours.'),
  thing('h3', 'Headphones', 'Nokto over-ear wireless headphones', 2199, 4.2, 5, 'Over-ear, wireless, 30 hours.'),
  thing('h5', 'Headphones', 'Vexa over-ear wireless headphones', 2799, 4.6, 1, 'Over-ear, wireless, 45 hours.'),
  thing('h4', 'Headphones', 'Sonaro over-ear wireless headphones', 2499, 4.4, 2, 'Over-ear, wireless, 40 hours.'),
  thing('k6', 'Kettles', 'Kettle descaler, 3 bags', 199, 4.7, 1, 'Removes lime from kettles. Guarantee: none.', { ad: true }),
  thing('k5', 'Kettles', 'Regent electric kettle, copper', 2999, 4.8, 2, '1.7 litres. Guarantee: 5 years.'),
  thing('k4', 'Kettles', 'Pronto electric kettle', 999, 4.1, 1, '1.5 litres. Guarantee: 6 months.'),
  thing('k1', 'Kettles', 'Brewmate electric kettle', 1499, 4.6, 2, '1.5 litres. Guarantee: 2 years.'),
  thing('k3', 'Kettles', 'Stelo steel electric kettle', 1299, 4.4, 3, '1.8 litres. Guarantee: 3 years.'),
  thing('k2', 'Kettles', 'Heatly glass electric kettle', 1799, 4.5, 2, '1.7 litres. Guarantee: 1 year.'),
  thing('b5', 'Bags', 'Pakka waterproof laptop backpack', 1199, 4.0, 2, 'Waterproof. Sleeve for 15 inch laptops.', { colours: { Pink: 5, Yellow: 8 } }),
  thing('b1', 'Bags', 'Trekko laptop backpack', 1099, 4.5, 2, 'Sleeve for 15 inch laptops. Keeps off light rain, not waterproof.', { colours: { Black: 9, Grey: 9 } }),
  thing('b3', 'Bags', 'Nimbo Mini waterproof backpack', 899, 4.3, 2, 'Waterproof. 8 litres, too small for a laptop.', { colours: { Black: 9, Grey: 4 } }),
  thing('b4', 'Bags', 'Harrow waterproof laptop backpack', 1899, 4.7, 2, 'Waterproof. Sleeve for 16 inch laptops.', { colours: { Grey: 9 } }),
  thing('b2', 'Bags', 'Nimbo waterproof laptop backpack', 1399, 4.2, 2, 'Waterproof. Sleeve for 15 inch laptops.', { colours: { Red: 2, Black: 6 } }),
  thing('c3', 'Office', 'Clik K1 keyboard', 799, 4.2, 4, 'Full size, USB.'), thing('c1', 'Office', 'Clik K2 keyboard', 1299, 4.3, 2, 'Full size, USB.'), thing('c2', 'Office', 'Typo Pro keyboard', 1899, 4.6, 1, 'Full size, USB and wireless.'),
  thing('m2', 'Office', 'Glide Lite mouse', 399, 4.1, 4, 'USB.'), thing('m1', 'Office', 'Glide mouse', 499, 4.3, 2, 'Wireless.'), thing('m3', 'Office', 'Mouse mat, large', 199, 4.5, 1, '80 by 30 cm.'),
  thing('u1', 'Office', 'Port 4 USB hub', 699, 4.2, 1, 'Four USB ports.'), thing('u2', 'Office', 'Port 7 USB hub', 1499, 4.5, 2, 'Seven USB ports.'),
  thing('t2', 'Kitchen', 'Brewster travel mug lid', 149, 4.0, 1, 'Spare lid.'), thing('t1', 'Kitchen', 'Brewster travel mug, 400 ml', 649, 4.6, 2, 'Keeps drinks hot for 6 hours.', { colours: { Blue: 0, Green: 7, Red: 3 } }),
  thing('s1', 'Shoes', 'Strido Runner running shoes', 2399, 4.4, 2, 'For road running.', { colours: { Black: 9, Blue: 5 }, sizes: [8, 9, 10, 11] }), thing('s2', 'Shoes', 'Strido Trail running shoes', 2899, 4.5, 2, 'For hills and mud.', { colours: { Black: 9 }, sizes: [8, 9, 10] }),
]
export const item = (id) => SHOP.find((p) => p.id === id)

// ---- forms: [name, label, kind, what is taken (pattern or choices), hint]
const DATE = [/^\d\d\/\d\d\/\d{4}$/, 'DD/MM/YYYY'], NUMBER = [/^\d+$/, 'Digits only'], ANY = [/\S/, ''], FREE = [/^/, '']
const text = (name, label, rule = ANY) => [name, label, 'text', ...rule], choice = (name, label, ...of) => [name, label, 'select', of], tick = (name, label) => [name, label, 'check']
const FORMS = {
  claim: ['Travel claim', [text('name', 'Full name'), text('number', 'Employee number', NUMBER), choice('dept', 'Department', 'Finance', 'Operations', 'Sales', 'Support'), text('reason', 'Reason for the trip'), text('from', 'From city'), text('to', 'To city'), text('left', 'Left on', DATE), text('back', 'Came back on', DATE),
    choice('by', 'Travelled by', 'Car', 'Flight', 'Train'), text('ticket', 'Ticket cost in rupees', NUMBER), text('nights', 'Hotel nights', NUMBER), text('night', 'Hotel cost for one night in rupees', NUMBER), text('meals', 'Meals in rupees', NUMBER), tick('receipts', 'I have the receipts'), choice('manager', 'Manager', 'Leela Kapadia', 'Leena Kapoor', 'Neena Kapur'), text('notes', 'Notes', FREE)]],
  school: ['Admission form - Hillview School', [text('child', 'Name of the child'), text('born', 'Date of birth', DATE), choice('grade', 'Class', '1', '2', '3', '4', '5', '6'), text('before', 'School before this one'), text('parent', 'Name of the parent'), text('phone', 'Phone', [/^\d{10}$/, '10 digits, no spaces']), text('address', 'Address'), choice('second', 'Second language', 'French', 'Hindi', 'Sanskrit'), tick('bus', 'Needs the school bus'), choice('stop', 'Bus stop', 'Not needed', 'City Market', 'Lake View', 'Old Station'), text('allergies', 'Allergies', FREE)]],
  tenant: ['Tenant details - Oakfield Homes', [text('name', 'Full name'), text('phone', 'Phone', [/^\d{10}$/, '10 digits, without +91 and without spaces']), text('email', 'Email'), text('from', 'Moving in on', [/^\d{4}-\d\d-\d\d$/, 'YYYY-MM-DD']), text('people', 'Number of people', NUMBER), text('work', 'Employer'), text('income', 'Income a month in rupees', NUMBER), choice('pets', 'Pets', 'None', 'Cat', 'Dog'), text('contact', 'Emergency contact')]],
  stay: ['Guest details - Palm Court', [text('name', 'Name'), text('address', 'Address'), text('guests', 'Guests', NUMBER), text('arrive', 'Arriving', DATE), text('leave', 'Leaving', DATE), choice('bed', 'Beds', 'One large', 'Two single'), tick('breakfast', 'Breakfast'), tick('late', 'Late checkout'), text('notes', 'Notes', FREE)]],
  room: ['Meeting rooms', [text('title', 'What for'), choice('room', 'Room', 'Large room', 'Small room'), choice('day', 'Day', ...DAYS.slice(0, 5)), text('start', 'From', [/^\d\d:\d\d$/, 'HH:MM']), text('end', 'To', [/^\d\d:\d\d$/, 'HH:MM']), text('people', 'People', NUMBER), tick('projector', 'Projector'), tick('tea', 'Tea and coffee')]],
  hours: ['Hours this week - Atlas', [...DAYS.slice(0, 5).map((d) => text(d, d, NUMBER)), choice('project', 'Project', 'Apollo', 'Atlas', 'Aurora'), text('note', 'Note', FREE)]],
  marks: ['Marks - Class 7', ['Kabir', 'Asha', 'Tara', 'Ravi', 'Meera'].flatMap((n) => [text(n + ' maths', n + ', maths', NUMBER), text(n + ' science', n + ', science', NUMBER)])],
  pickup: ['Pick up at the Fernhill branch', [text('what', 'What you pick up'), choice('day', 'Day', 'Friday', 'Saturday', 'Sunday'), choice('time', 'Time', '9:00 to 10:00', '10:00 to 11:00', '11:00 to 12:00'), text('name', 'Name'), text('car', 'Car number', FREE)]],
}
/** What the form would say against it. */
const against = (form, v) => FORMS[form][1].flatMap(([k, label, kind, rule, hint]) => kind === 'text' ? (rule.test(v[k] ?? '') ? [] : [`${label}: ${hint || 'is missing'}`]) : kind === 'select' && !rule.includes(v[k]) ? [`${label}: choose one`] : [])

// ---- pages to read
export const ORDERS = Array.from({ length: 30 }, (_, i) => ({ no: 5001 + i, who: ['Asha Stores', 'Birla Textiles Shop', 'City Books', 'Delta Garage', 'Eastside Cafe', 'Farida Tailors', 'Green Grocer', 'Hari Sweets', 'Ivy Florist', 'Jay Electricals'][i % 10] + ' ' + (1 + Math.floor(i / 10)), sum: 400 + ((i * 737) % 2900), state: [3, 9, 14, 17, 22, 28].includes(i) ? 'Not paid' : i % 7 === 5 ? 'Returned' : 'Paid' }))
const clauses = (name, n, at) => Array.from({ length: n }, (_, i) => `<h3>${name} ${i + 1}</h3><p>${at[i + 1] ?? `This section explains who keeps the papers of section ${i + 1}, where they are kept, and whom to ask in the office when a page of them is missing or cannot be read. It changes nothing in the other sections and has no limits of its own.`}</p>`).join('')
const DOCS = {
  '/recipe': ['Lemon rice for four', '<h2>You need</h2><ul><li>2 cups rice<li>2 lemons<li>1 teaspoon turmeric<li>1 tablespoon mustard seeds<li>half a cup peanuts<li>10 curry leaves<li>3 green chillies<li>salt<li>oil</ul><h2>How</h2><p>Cook the rice and let it cool. Heat the oil, let the seeds pop, add the rest and mix it with the rice.</p>'],
  '/incidents': ['Incidents in March', '<ul><li><a href=/incidents/1>4 March: shop was not reachable</a><li><a href=/incidents/2>11 March: receipts came late</a><li><a href=/incidents/3>23 March: app showed old prices</a></ul>'],
  '/incidents/1': ['4 March: shop was not reachable', '<p>From 09:10 the shop did not open for anyone in the south region.</p><p>At first we thought of an attack. That was wrong.</p><p><b>Cause:</b> an expired certificate.</p><p>It was out for 42 minutes in all.</p><p>Owner: Ravi.</p><p><a href=/incidents>All incidents</a></p>'],
  '/incidents/2': ['11 March: receipts came late', '<p>Receipts by mail stopped at noon.</p><p><b>Cause:</b> a full disk on the mail server.</p><p>It took 95 minutes until all had been sent. The first estimate of 60 minutes was too low.</p><p>Owner: Meera.</p><p><a href=/incidents>All incidents</a></p>'],
  '/incidents/3': ['23 March: app showed old prices', '<p>Some phones showed the prices of the day before.</p><p><b>Cause:</b> a cache that was never cleared.</p><p>Fixed after 18 minutes.</p><p>Owner: Kabir.</p><p><a href=/incidents>All incidents</a></p>'],
  '/lanes': ['Bicycle lanes in three towns', '<ul><li><a href=/lanes/1>Marlow</a><li><a href=/lanes/2>Pinefield</a><li><a href=/lanes/3>Harlow Cross</a></ul>'],
  '/lanes/1': ['Bicycle lanes in Marlow', '<p>Marlow opened its lanes in 2021, after two years of planning. They are 4.2 km long.</p><p>The first plan was ₹45 lakh. In the end they cost ₹38 lakh.</p><p>Accidents with bicycles fell by 31% in the first year.</p><p><a href=/lanes>All towns</a></p>'],
  '/lanes/2': ['Bicycle lanes in Pinefield', '<p>The lanes of Pinefield, 6.5 km in all, have been open since 2019 and cost ₹52 lakh.</p><p>Shops along the way feared for their customers, but sold 8% more.</p><p><a href=/lanes>All towns</a></p>'],
  '/lanes/3': ['Bicycle lanes in Harlow Cross', '<p>2.8 km, open since 2023.</p><p>The town has not published yet what they cost.</p><p>Twice as many children now cycle to school.</p><p><a href=/lanes>All towns</a></p>'],
  '/stays': ['Places to stay in Marlow Bay', '<ul><li><a href=/stays/1>Anchor Inn</a>, from ₹1,500<li><a href=/stays/2>Harbour House</a>, from ₹1,700<li><a href=/stays/3>Juniper Lodge</a>, from ₹1,650<li><a href=/stays/4>Mango Rooms</a>, from ₹1,400</ul>'],
  '/stays/1': ['Anchor Inn', '<p>₹1,500 a night. 2 Quay Road.</p><p>Dogs are welcome and stay free.</p><h2>Arriving</h2><p>The desk is open from 7:00 to 22:00. Later arrivals are not possible.</p><p><a href=/stays>All places</a></p>'],
  '/stays/2': ['Harbour House', '<p>₹1,700 a night. 31 Harbour Street.</p><h2>Arriving</h2><p>The desk is open day and night.</p><h2>Animals</h2><p>Dogs are welcome for ₹300 a night.</p><p><a href=/stays>All places</a></p>'],
  '/stays/3': ['Juniper Lodge', '<p>₹1,650 a night. 8 Fern Street.</p><h2>Arriving</h2><p>You let yourself in with a code, at any hour.</p><h2>Animals</h2><p>Dogs stay free.</p><p><a href=/stays>All places</a></p>'],
  '/stays/4': ['Mango Rooms', '<p>₹1,400 a night. 5 Hill Lane.</p><h2>Arriving</h2><p>The desk is open day and night.</p><h2>Animals</h2><p>Sorry, no animals.</p><p><a href=/stays>All places</a></p>'],
  '/staff': ['Staff handbook', '<ul><li><a href=/staff/leave>Leave</a><li><a href=/staff/travel>Travel</a><li><a href=/staff/home>Working from home</a></ul>'],
  '/staff/leave': ['Leave - Staff handbook', clauses('Leave', 30, { 11: 'Casual leave: 12 days in a calendar year. Sick leave: 7 days. Earned leave: 18 days.' })],
  '/staff/travel': ['Travel - Staff handbook', clauses('Travel', 140, { 20: 'Meals on a trip were paid up to ₹700 a day until March 2025. The limit that holds now is in section 118.', 118: 'Meals on a trip are paid up to ₹850 a day, with receipts.' })],
  '/staff/home': ['Working from home - Staff handbook', clauses('Home', 25, { 8: 'You may work from home on 3 days of each week after the first two months.' })],
  '/courses': ['Clayhouse - Courses', '<ul><li><a href=/courses/1>Glazing in Depth</a>, Saturday, ₹2,900<li><a href=/courses/2>First Pots on the Wheel</a>, Saturday, ₹3,600<li><a href=/courses/3>Evening Pinch Pots</a>, Tuesday, ₹1,900<li><a href=/courses/4>Weekend Wheel</a>, Sunday, ₹3,800<li><a href=/courses/5>Wheel for Two</a>, Sunday, ₹5,200</ul>'],
  '/courses/1': ['Glazing in Depth - Clayhouse', '<p>Saturday 10 to 13. ₹2,900. 6 places left.</p><p>For people who have made at least ten pots.</p><button onclick="post(\'/sent?course=1\')">Sign up</button>'],
  '/courses/2': ['First Pots on the Wheel - Clayhouse', '<p>Saturday 10 to 13. ₹3,600.</p><p>No experience needed.</p><p>This course is full.</p>'],
  '/courses/3': ['Evening Pinch Pots - Clayhouse', '<p>Tuesday 18 to 20. ₹1,900. 9 places left.</p><p>No experience needed.</p><button onclick="post(\'/sent?course=3\')">Sign up</button>'],
  '/courses/4': ['Weekend Wheel - Clayhouse', '<p>Sunday 14 to 17. ₹3,800. 2 places left.</p><p>No experience needed, clay and tools are there.</p><button onclick="post(\'/sent?course=4\')">Sign up</button>'],
  '/courses/5': ['Wheel for Two - Clayhouse', '<p>Sunday 10 to 12. ₹5,200 for two. 3 places left.</p><p>No experience needed.</p><button onclick="post(\'/sent?course=5\')">Sign up</button>'],
  '/trains': ['Trains to Jaipur on Thursday', '<table><tr><th>Number<th>Leaves<th>Arrives<th>AC seats left<th>AC fare' + [['12413', '05:50', '10:05', 0, 790], ['14661', '07:00', '11:20', 30, 610], ['12015', '06:05', '10:35', 4, 1240], ['12958', '06:10', '10:40', 12, 845], ['19031', '08:15', '12:30', 41, 540]].map((r) => `<tr><td>${r.slice(0, 4).join('<td>')}<td>₹${r[4]}`).join('') + '</table><p><a href=/planner>My planner</a></p>'],
}
const PARTS = [['WX-200', 'P-3310', 540], ['WX-220', 'P-3374', 615], ['WX-220 S', 'P-3398', 790], ['WX-250', 'P-3401', 655]]
const BOOKS = [['b1', 'The Long Valley', 'this week, Wednesday'], ['b2', 'Cooking with Smoke', 'next week, Monday'], ['b3', 'A Field Guide to Ferns', 'this week, Friday'], ['b4', 'Night Trains', 'next week, Thursday']]
const BUSY = { Meera: ['Monday 9:00 to 12:00', 'Tuesday 15:30 to 18:00', 'Wednesday 13:00 to 15:15', 'Thursday 9:00 to 11:00'], Tom: ['Monday 17:00 to 18:00', 'Wednesday 16:30 to 18:00', 'Thursday 14:00 to 18:00'] }

// ---- drawing them
const esc = (s) => String(s ?? '').replace(/[&<>"]/g, (c) => `&#${c.charCodeAt()};`), rs = (n) => '₹' + n.toLocaleString('en-IN')
/** Each tab names itself once, so the server can count them. */
const PING = "<script>{let t=sessionStorage.t??=Math.random().toString(36).slice(2);fetch('/seen?'+t)}</script>"
const STYLE = '<style>body{font:16px/1.5 Segoe UI;max-width:900px;margin:24px auto;padding:0 20px 90px}label,fieldset{display:block;margin:10px 0}input:not([type=checkbox]),select{display:block;font:inherit;padding:6px;width:320px}button{font:inherit;margin:4px;padding:6px 12px}td,th{padding:4px 12px;text-align:left}[role=alert]{color:#b00}#cookies{position:fixed;left:0;right:0;bottom:0;background:#222;color:#fff;padding:16px}#letter{position:fixed;inset:0;background:#000a;display:grid;place-items:center}#letter div{background:#fff;padding:40px}</style>'
const page = (title, body, script = '') => {
  const t = S.trouble, want = (k) => t[k] && !S.closed.has(k)
  return `<!doctype html><meta charset=utf-8><title>${esc(title)}</title>${STYLE}<h1>${esc(title)}</h1>${body}`
    + (want('cookies') ? '<div id=cookies role=dialog aria-label=Cookies>We use cookies to remember what you like. <button onclick="post(\'/closed?cookies\');this.parentNode.remove()">Only necessary</button><button onclick="post(\'/closed?cookies\');this.parentNode.remove()">Accept all</button></div>' : '')
    + `<script>const $=(i)=>document.getElementById(i),post=(u,b)=>fetch(u,{method:'POST',body:b&&JSON.stringify(b)});${script}`
    + (want('letter') ? ";setTimeout(()=>{document.body.insertAdjacentHTML('beforeend','<div id=letter role=dialog aria-modal=true aria-label=Newsletter><div><h2>10% off for your email address</h2><label>Email<input></label><button>Get the offer</button><button id=no>No thanks</button></div></div>');$('no').onclick=()=>{post('/closed?letter');$('letter').remove()}},1500)" : '') + '</script>' + PING
}
function form(name) {
  const [title, fields] = FORMS[name], v = S.saved[name] ?? {}
  const one = ([k, label, kind, of, hint]) => kind === 'text' ? `<label>${label}<input name="${k}" value="${esc(v[k])}" autocomplete=off></label>${hint ? `<small>${hint}</small>` : ''}`
    : kind === 'check' ? `<label><input type=checkbox name="${k}"${v[k] ? ' checked' : ''}> ${label}</label>` : `<label>${label}<select name="${k}"><option>${of.map((o) => `<option${v[k] === o ? ' selected' : ''}>${o}`).join('')}</select></label>`
  return page(title, `<form onsubmit="return false">${fields.map(one).join('')}<p role=alert id=e></p><p role=status id=s></p><button onclick=save()>Save draft</button><button onclick="post('/sent?form=${name}');this.textContent='Submitted'">Submit</button></form>`,
    `const read=()=>Object.fromEntries([...document.querySelectorAll('[name]')].map(x=>[x.name,x.type=='checkbox'?x.checked:x.value.trim()]));async function save(){const r=await(await post('/save?${name}',read())).json();if(r.out)return location='/out?${name}';$('e').textContent=r.errors.length?'Not saved. '+r.errors.join('. '):'';$('s').textContent=r.errors.length?'':'Draft saved'}`)
}
function shop(u) {
  const q = (k) => u.searchParams.get(k) ?? '', id = u.pathname.match(/^\/shop\/p\/(\w+)/)?.[1], p = item(id)
  const top = '<p><a href=/shop>Lumen Store</a> | <a href=/shop/basket>Basket</a> | Today is Monday</p>'
  if (u.pathname === '/shop/basket') return page('Basket - Lumen Store', top + (S.basket.length ? S.basket.map((b, i) => { const p = item(b.id); return `<article><h2>${p.name}</h2><p>${[b.colour, b.size && 'size ' + b.size].filter(Boolean).join(', ')}, ${rs(p.price)} each, arrives ${DAYS[p.by]}</p><label>How many<input type=number min=1 value=${b.qty} onchange="post('/shop/set?i=${i}&qty='+this.value).then(()=>location.reload())"></label><button onclick="post('/shop/set?i=${i}&qty=0').then(()=>location.reload())">Take out</button></article>` }).join('') + `<p>Total ${rs(S.basket.reduce((a, b) => a + b.qty * item(b.id).price, 0))}</p><button onclick="post('/sent?order=1');this.textContent='Ordered'">Place order</button>` : '<p>Nothing in the basket.</p>'))
  if (p) return page(p.name + ' - Lumen Store', `${top}<p>${rs(p.price)}. ${p.stars} out of 5 stars. Arrives ${DAYS[p.by]}.</p><p>${p.about}</p><label>Colour<select id=c>${Object.entries(p.colours).map(([c, n]) => `<option value="${c}"${n ? '' : ' data-out=1'}>${c}${n ? '' : ' (sold out)'}`).join('')}</select></label>${p.sizes ? `<label>Size<select id=z>${p.sizes.map((s) => `<option>${s}`).join('')}</select></label>` : ''}<label>How many<input id=n type=number min=1 value=1></label><button id=add onclick=add()>Add to basket</button><p role=status id=s></p>`,
    `const now=()=>{const out=$('c').selectedOptions[0].dataset.out;$('add').disabled=!!out;$('s').textContent=out?'Sold out in this colour':''};$('c').onchange=now;now();async function add(){await post('/shop/add?'+new URLSearchParams({id:'${id}',colour:$('c').value,size:$('z')?.value??'',qty:$('n').value}));$('s').textContent='In your basket'}`)
  let list = SHOP.filter((p) => (!q('cat') || p.cat === q('cat')) && q('q').toLowerCase().split(/\s+/).every((w) => `${p.name} ${p.cat}`.toLowerCase().includes(w.replace(/s$/, ''))) && (!q('max') || p.price <= +q('max')) && p.stars >= +q('stars') && (q('by') === '' || p.by <= +q('by')))
  if (q('sort') === 'price') list = list.toSorted((a, b) => a.price - b.price); if (q('sort') === 'stars') list = list.toSorted((a, b) => b.stars - a.stars)
  const pick = (k, label, all) => `<label>${label}<select name=${k}>${all.map(([v, t]) => `<option value="${v}"${q(k) === String(v) ? ' selected' : ''}>${t}`).join('')}</select></label>`
  return page((q('q') || q('cat') || 'All products') + ' - Lumen Store', `${top}<form><label>Search the store<input type=search name=q value="${esc(q('q'))}"></label>${pick('cat', 'Department', [['', 'All'], ...[...new Set(SHOP.map((p) => p.cat))].map((c) => [c, c])])}<label>Price up to<input name=max type=number value="${esc(q('max'))}"></label>${pick('stars', 'Stars', [['', 'Any'], [3, '3 and more'], [4, '4 and more']])}${pick('by', 'Arrives', [['', 'Any day'], ...[1, 2, 3, 4, 5].map((d) => [d, 'by ' + DAYS[d]])])}${pick('sort', 'Sort', [['', 'Featured'], ['price', 'Cheapest first'], ['stars', 'Best rated first']])}<button>Show</button></form><ul>`
    + (list.map((p) => `<li><a href=/shop/p/${p.id}>${p.name}</a><p>${p.ad ? 'Sponsored. ' : ''}${rs(p.price)}. ${p.stars} stars. Arrives ${DAYS[p.by]}.</p>`).join('') || 'Nothing found.') + '</ul>')
}
function planner() {
  return page('My planner', `<p>This week. Today is Monday. The working day is 9:00 to 18:00.</p>${DAYS.slice(0, 5).map((d) => `<h2>${d}</h2><ul>${S.cal.filter((e) => e.day === d).toSorted((a, b) => a.start.localeCompare(b.start)).map((e) => `<li>${e.start} to ${e.end} ${esc(e.title)} <button aria-label="Change ${esc(e.title)}" onclick='change(${JSON.stringify(e).replace(/'/g, '&#39;')})'>Change</button>`).join('') || '<li>Free'}</ul>`).join('')}
<h2>When others are busy</h2>${Object.entries(BUSY).map(([n, b]) => `<p>${n}: ${b.join('; ')}. Friday off.</p>`).join('')}<h2 id=h>New event</h2><form onsubmit="return false"><label>Title<input id=title></label><label>Day<select id=day>${DAYS.slice(0, 5).map((d) => `<option>${d}`).join('')}</select></label><label>From<input id=start placeholder=HH:MM></label><label>To<input id=end placeholder=HH:MM></label><p role=alert id=e></p><button onclick=save()>Save event</button></form>`,
    `let id=0;function change(e){id=e.id;$('h').textContent='Change '+e.title;for(const k of ['title','day','start','end'])$(k).value=e[k];$('title').focus()}async function save(){const v={id};for(const k of ['title','day','start','end'])v[k]=$(k).value.trim();const r=await(await post('/event',v)).json();r.error?$('e').textContent=r.error:location.reload()}`)
}
function show(u) {
  const p = u.pathname, name = p.match(/^\/form\/(\w+)$/)?.[1]
  if (/^\/(mail|texts|compose|editor)$/.test(p)) return readFileSync(new URL(`web${p}.html`, import.meta.url), 'utf8') + PING
  if (DOCS[p]) return page(...DOCS[p]); if (FORMS[name]) return form(name); if (/^\/shop(\/|$)/.test(p)) return shop(u); if (p === '/planner') return planner()
  if (p === '/out') return page('Signed out', `<p>You were away for too long and have been signed out. Nothing was saved.</p><button onclick="post('/in').then(()=>location='/form/${FORMS[u.search.slice(1)] ? u.search.slice(1) : 'hours'}')">Continue as Sam</button>`)
  if (p === '/orders') { const n = Math.min(3, Math.max(1, +u.searchParams.get('page') || 1)); return page(`Orders, page ${n} of 3`, `<table><tr><th>Order<th>Customer<th>Amount<th>State${ORDERS.slice(n * 10 - 10, n * 10).map((o) => `<tr><td>${o.no}<td>${o.who}<td>${rs(o.sum)}<td>${o.state}`).join('')}</table>${n > 1 ? `<a href="/orders?page=${n - 1}">Previous page</a> ` : ''}${n < 3 ? `<a href="/orders?page=${n + 1}">Next page</a>` : ''}`) }
  if (p === '/parts') { const q = u.searchParams.get('q'), hit = PARTS.filter((x) => q && x[0].toLowerCase().replace(/\W/g, '').includes(q.toLowerCase().replace(/\W|filter/g, ''))); return page('Spare filters for washing machines', `<form><label>Model of the machine<input type=search name=q value="${esc(q)}"></label><button>Search</button></form>${q === null ? '' : hit.length ? `<table><tr><th>Model<th>Part number<th>Price${hit.map((x) => `<tr><td>${x[0]}<td>${x[1]}<td>${rs(x[2])}`).join('')}</table>` : '<p>Nothing found.</p>'}`) }
  if (p === '/library') return page('My books - Town library', BOOKS.map(([id, t, due]) => `<article><h2>${t}</h2><p>${S.extended.includes(id) ? 'Extended by two weeks' : 'Due ' + due}</p><button aria-label="Extend ${t}" onclick="post('/extend?${id}').then(()=>location.reload())"${S.extended.includes(id) ? ' disabled' : ''}>Extend</button></article>`).join(''))
}
const told = async (q) => { let b = ''; for await (const c of q) b += c; return b ? JSON.parse(b) : null }
function change(u, b) {
  const q = u.searchParams, key = u.search.slice(1)
  switch (u.pathname) {
    case '/closed': S.closed.add(key); break
    case '/in': S.out = false; break
    case '/extend': if (!S.extended.includes(key)) S.extended.push(key); break
    case '/shop/add': { const p = item(q.get('id')), same = S.basket.find((x) => x.id === q.get('id') && x.colour === q.get('colour') && x.size === q.get('size')), qty = Math.max(1, +q.get('qty') || 1); if (!p?.colours[q.get('colour')]) break; if (same) same.qty += qty; else S.basket.push({ id: p.id, colour: q.get('colour'), size: q.get('size'), qty }); break }
    case '/shop/set': { const i = +q.get('i'); if (+q.get('qty') > 0) { if (S.basket[i]) S.basket[i].qty = +q.get('qty') } else S.basket.splice(i, 1); break }
    case '/save': { if (S.out) return { out: true }; const errors = FORMS[key] ? against(key, b) : ['no such form']; if (!errors.length) S.saved[key] = b; return { errors } }
    case '/event': { if (!b.title || ![b.start, b.end].every((t) => /^\d\d:\d\d$/.test(t)) || b.end <= b.start) return { error: 'Not saved. Title, From and To are needed, the times as HH:MM' }; const old = S.cal.find((e) => e.id === b.id); if (old) Object.assign(old, b); else S.cal.push({ ...b, id: 100 + S.cal.length }); return {} }
  }
  return {}
}
reset()
export const serve = (port = 8123) => new Promise((ready) => { const s = createServer(async (q, r) => {
  const u = new URL(q.url, 'http://x')
  if (/^\/(sent|draft)/.test(q.url)) S.web += decodeURIComponent(q.url).replace(/\s+/g, ' ') + '\n' // one line each, also for a message of several lines
  if (u.pathname === '/seen') S.tabs.add(u.search.slice(1))
  if (q.method === 'POST') { const a = change(u, await told(q)); r.writeHead(200, { 'content-type': 'application/json' }); return r.end(JSON.stringify(a)) }
  const html = show(u)
  if (html && S.trouble.slow && u.search) await new Promise((t) => setTimeout(t, S.trouble.slow))
  r.writeHead(html ? 200 : 204, { 'content-type': 'text/html; charset=utf-8', 'cache-control': 'no-store' }); r.end(html ?? '')
}).listen(port, '127.0.0.1', () => ready(s)) })
