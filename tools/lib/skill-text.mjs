// 官方客户端技能表的描述清洗。原始描述里混有条件奇穴块、buff 占位符和
// 伤害数值占位；这里只保留无条件的基础描述，供悬浮提示直接展示。

const CONDITIONAL_TAGS = ["TALENT", "TALENT_CORE", "EnchantID"];

export function stripConditionalBlocks(text) {
  if (!text) return "";
  let out = "";
  let i = 0;

  while (i < text.length) {
    const lt = text.indexOf("<", i);
    if (lt < 0) {
      out += text.slice(i);
      break;
    }
    out += text.slice(i, lt);

    const match = /^<([A-Za-z_]+)/.exec(text.slice(lt));
    if (!match || !CONDITIONAL_TAGS.includes(match[1])) {
      const gt = text.indexOf(">", lt);
      if (gt < 0) {
        out += text.slice(lt);
        break;
      }
      out += text.slice(lt, gt + 1);
      i = gt + 1;
      continue;
    }

    // 条件块的结束位置：允许块内再嵌套 <SUB ...> 这类标签。
    let depth = 0;
    let j = lt;
    while (j < text.length) {
      if (text[j] === "<") depth++;
      else if (text[j] === ">") {
        depth--;
        if (depth === 0) {
          j++;
          break;
        }
      }
      j++;
    }
    i = j;
  }

  return out;
}

export function expandBuffTags(text, lookup) {
  if (!text) return "";
  return text.replace(/<BUFF\s+([^>]*)>/g, (_tag, rawAttrs) => {
    const attrs = rawAttrs.trim().split(/\s+/);
    if (attrs.length < 3) return "";
    if (attrs[2] === "time") return "一段时间";
    if (attrs[2] !== "desc") return "";

    const id = attrs[0];
    const level = attrs[1];
    if (!/^\d+$/.test(id) || !/^\d+$/.test(level)) return "";

    const desc = lookup?.(id, level);
    return typeof desc === "string" ? desc : "";
  });
}

export function normalizeDesc(text) {
  if (!text) return "";

  let out = text
    // 源表里的换行是字面量 \n，不是真正的换行符。
    .replace(/\\n/g, "\n")
    // 剩余的所有标签（伤害占位、名词占位等）直接去掉。
    .replace(/<[^>]*>/g, "")
    .replace(/\(\s*\+?\s*\)/g, "")
    .replace(/（\s*）/g, "")
    .replace(/提高点/g, "提高")
    .replace(/(造成|受到|附加|化解|回复|恢复|消耗|产生|扣除)点/g, "$1")
    .replace(/[：:]\s*。/g, "。")
    .replace(/[，,]\s*。/g, "。")
    .replace(/[；;]\s*。/g, "。")
    .replace(/。{2,}/g, "。")
    .replace(/[ \t]+/g, " ");

  out = out
    .split("\n")
    .map((line) => line.trim())
    .join("\n")
    .replace(/\n{3,}/g, "\n\n")
    .trim();

  return out.replace(/^[，,。；;：:、\s]+/, "");
}

export function cleanOfficialDesc(text, lookup) {
  if (!text) return "";
  return normalizeDesc(expandBuffTags(stripConditionalBlocks(text), lookup));
}
