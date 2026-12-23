// Finds effects by what somebody half remembers. The same as `lx-contract/src/fuzzy.rs`, where it is explained.
const fuzzy = (() => {
  const kinds = EFFECT_KINDS.trim().split('\n').map(l => l.split('\t')).map(([chinese, words]) => [chinese, words.split(',')])
  const letter = c => /[\p{L}\p{N}]/u.test(c), digit = c => /\p{N}/u.test(c), big = c => /\p{Lu}/u.test(c)
  const letters = s => {
    const all = []
    let last = ' '
    for (const c of s) {
      if (letter(c)) {
        const first = !letter(last) || big(c) && !big(last) || digit(c) !== digit(last);
        [...c.toLowerCase()].forEach((c, i) => all.push([c, first && !i]))
      }
      last = c
    }
    return all
  }
  const initials = (word, text, w = 0, i = 0) => {
    if (w === word.length) return true
    if (text[i]?.[0] !== word[w]) return false
    if (initials(word, text, w + 1, i + 1)) return true
    for (let k = i + 2; k < text.length; k++) if (text[k][1] && initials(word, text, w + 1, k)) return true
    return false
  }
  const scattered = (word, text, i) => {
    let n = 0
    for (const t of text.slice(i, i + word.length * 2 + 1)) if (t[0] === word[n]) n++
    return n === word.length
  }
  const wrong = (word, text) => {
    const row = [...word, 0].map((_, i) => i)
    let best = word.length
    for (const [c] of text) {
      let corner = 0
      for (let i = 1; i < row.length; i++) {
        const here = Math.min(corner + (word[i - 1] !== c), row[i] + 1, row[i - 1] + 1)
        corner = row[i]
        row[i] = here
      }
      best = Math.min(best, row[word.length])
    }
    return best
  }
  const NO = Infinity
  const one = (word, text) => {
    let whole = NO
    for (let i = 0; i + word.length <= text.length; i++) if (word.every((c, k) => text[i + k][0] === c)) whole = Math.min(whole, i ? text[i][1] ? 1 : 2 : 0)
    if (whole < NO) return whole
    const from = test => text.some((t, i) => t[1] && test(i)), n = word.length
    return n > 1 && from(i => initials(word, text, 0, i)) ? 4 : n > 2 && from(i => scattered(word, text, i)) ? 6 : n > 4 && wrong(word, text) <= Math.floor(n / 5) ? 8 : NO
  }
  /** How well this fits: 0 is best, Infinity does not fit. */
  return (wanted, name, maker = '', kind = '') => {
    const [n, m, k] = [name, maker, kind].map(letters)
    return wanted.trim().split(/\s+/).reduce((sum, w) => {
      const word = letters(w).map(c => c[0])
      if (!word.length) return sum
      const near = one(word, k), meant = kinds.some(([chinese, words]) => chinese.startsWith(word.join('')) && words.some(x => [n, k].some(t => one([...x], t) < 2)))
      return sum + Math.min(one(word, n), one(word, m) + 3, near < 2 ? near + 3 : NO, meant ? 5 : NO)
    }, 0)
  }
})()
