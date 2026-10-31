from pathlib import Path
import tokenize,io
p=Path('制作/测试-20261030/finalize_content.py');s=p.read_text(encoding='utf-8');t=[]
for token in tokenize.generate_tokens(io.StringIO(s).readline):
 if token.type==tokenize.STRING and '\\' in token.string and token.string[0] in "'\"" and any(v in token.string for v in ['\\begin','\\frac']):token=token._replace(string='r'+token.string)
 t.append(token)
p.write_text(tokenize.untokenize(t),encoding='utf-8')
