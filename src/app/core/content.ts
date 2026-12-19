import type { Chronicle, EventEntry, Featured, NewsEntry, NewsItem } from './models';

export const SITE = 'https://lasthearth.ru';

/** Первый слайд главной — о сервере; он есть всегда, даже без сети. */
const ABOUT: Featured = {
  kicker: 'Ролевой сервер Vintage Story',
  title: 'Последний',
  titleSecond: 'очаг',
  text: 'Мир остывает. Здесь ещё горит огонь — у него торгуют, судят, куют и пишут свою летопись.',
  action: 'О мире Last Hearth',
  reelTitle: 'Последний очаг',
  reelMeta: 'О сервере',
  art: 'art/3.webp',
  artPosition: 'center 40%',
  url: SITE,
};

/** Свои картины — для записей без обложки, по кругу. */
const ARTS = ['art/castle-recruit.webp', 'art/4.webp', 'art/7.webp', 'art/battle-courtrai.webp'];

const MONTHS = ['января', 'февраля', 'марта', 'апреля', 'мая', 'июня', 'июля', 'августа', 'сентября', 'октября', 'ноября', 'декабря'];

/** «17 декабря» по местному времени игрока. */
export function dayMonth(iso: string): string {
  const d = new Date(iso);
  return isNaN(+d) ? '' : `${d.getDate()} ${MONTHS[d.getMonth()]}`;
}

/** «21 декабря, 19:00». */
export function dayTime(iso: string): string {
  const d = new Date(iso);
  if (isNaN(+d)) return '';
  return `${dayMonth(iso)}, ${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`;
}

/** Заголовок в две строки примерно поровну: «Сделка» / «„По рукам“». */
function split(title: string): [string, string] {
  const words = title.split(/\s+/).filter(Boolean);
  if (words.length < 2) return [title, ''];
  let best = 1;
  let bestDiff = Infinity;
  for (let i = 1; i < words.length; i++) {
    const diff = Math.abs(words.slice(0, i).join(' ').length - words.slice(i).join(' ').length);
    if (diff < bestDiff) [best, bestDiff] = [i, diff];
  }
  return [words.slice(0, best).join(' '), words.slice(best).join(' ')];
}

/** Короткое имя для ленты под слайдом. */
function short(title: string, max = 28): string {
  return title.length <= max ? title : `${title.slice(0, max).replace(/\s+\S*$/, '')}…`;
}

function fromEvent(e: EventEntry, art: string): Featured {
  const [a, b] = split(e.title);
  const where = e.location ? ` · ${e.location}` : '';
  return {
    kicker: `Событие · ${dayTime(e.startsAt)}${where}`,
    title: a,
    titleSecond: b,
    text: e.text || 'Подробности — на сайте сервера.',
    action: 'Подробнее на сайте',
    reelTitle: short(e.title),
    reelMeta: `Событие · ${dayMonth(e.startsAt)}`,
    art: e.art ?? art,
    url: e.url,
  };
}

function fromNews(n: NewsEntry, art: string): Featured {
  const [a, b] = split(n.title);
  return {
    kicker: `Летопись · ${dayMonth(n.at)}`,
    title: a,
    titleSecond: b,
    text: n.text,
    action: 'Читать в летописи',
    reelTitle: short(n.title),
    reelMeta: `Летопись · ${dayMonth(n.at)}`,
    art: n.art ?? art,
    url: n.url,
  };
}

/** Слайды главной: о сервере, ближайшее событие и свежие записи летописи — не больше четырёх. */
export function featuredFrom(ch: Chronicle | null): Featured[] {
  const out = [ABOUT];
  if (!ch) return out;
  let art = 0;
  const now = Date.now();
  const next = ch.events.find((e) => +new Date(e.endsAt ?? e.startsAt) + (e.endsAt ? 0 : 2 * 3600e3) > now);
  if (next) out.push(fromEvent(next, ARTS[art++ % ARTS.length]));
  for (const n of ch.news) {
    if (out.length >= 4) break;
    out.push(fromNews(n, ARTS[art++ % ARTS.length]));
  }
  return out;
}

/** Записи для страницы «Летопись». */
export function newsFrom(ch: Chronicle | null): NewsItem[] {
  return (ch?.news ?? []).map((n, i) => ({
    kicker: `Летопись · ${dayMonth(n.at)}`,
    title: n.title,
    text: n.text,
    art: n.art ?? ARTS[i % ARTS.length],
    url: n.url,
  }));
}
