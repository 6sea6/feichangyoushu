export type BasketItem = {question_id:number; score:number; answer_space:number};
export type PaperSettings = {default_score:number; answer_space:number; space_mode?:'auto'|'manual'; answer_placeholder?:boolean};
export type Basket = {id:number; name:string; question_ids:number[]; items?:BasketItem[]; settings?:PaperSettings};
export type BasketRow = {key:string; questionId:number; item?:BasketItem};

export const newBasketRow = (questionId:number):BasketRow => ({key:crypto.randomUUID(),questionId});

export function appendQuestions(rows:BasketRow[], ids:number[]):BasketRow[] {
  const present = new Set(rows.map(row=>row.questionId));
  const additions = Array.from(new Set(ids)).filter(id=>!present.has(id)).map(newBasketRow);
  return additions.length ? [...rows,...additions] : rows;
}

export function paperFromBasket(basket:Basket|null, previous:BasketRow[] = []) {
  const saved = basket?.settings;
  const settings:PaperSettings = {
    ...saved,
    default_score:saved?.default_score ?? 5,
    answer_space:saved?.answer_space ?? 3,
    space_mode:saved?.space_mode || 'auto',
    answer_placeholder:saved?.answer_placeholder ?? false,
  };
  const ids = basket?.question_ids ?? basket?.items?.map(item=>item.question_id);
  const items = new Map<number,BasketItem[]>();
  // Older baskets can carry only question_ids. Match item overrides by occurrence.
  for (const item of [...(basket?.items ?? [])].reverse()) {
    const id = Number(item.question_id);
    const group = items.get(id);
    if (group) group.push(item); else items.set(id,[item]);
  }
  const rows = ids?.map(Number).map((id,index) => ({
    ...(previous[index]?.questionId===id ? previous[index] : newBasketRow(id)),
    item:items.get(id)?.pop(),
  })) ?? previous;
  return {name:basket?.name ?? '数学课堂练习',settings,rows};
}

export function paperState(name:string, rows:BasketRow[], settings:PaperSettings) {
  const items = rows.map(({questionId,item})=>({
    ...item,
    question_id:questionId,
    score:item?.score ?? settings.default_score,
    answer_space:item?.answer_space ?? settings.answer_space,
  }));
  return {name,settings,complete_items:true,question_ids:items.map(item=>item.question_id),items};
}
