"""Rebuild independent Russian test clips locally with Windows OneCore voices."""
import hashlib
import json
import pathlib
import struct
import subprocess
import tempfile
import wave

HERE = pathlib.Path(__file__).resolve().parent
VOICES = ("Microsoft Irina", "Microsoft Pavel")
GROUPS = ("train", "test")
# name, pronunciation in Russian, two unique sentences, two short window titles
CASES=(
("4PDA","фо пэ дэ а","Скачай приложение с сайта {}.","На форуме {} я нашёл инструкцию.","Обсуждения","Каталог"),
("Claude","клод","Я открыл чат с моделью {}.","Скажи, что ответил ассистент {}.","Беседа","Проекты"),
("Grok","грок","Мой любимый бот называется {}.","Мне нравится, как эта модель {} рисует картинки.","Запрос","Профиль"),
("ZetaBox","зетабокс","Наш сервис называется {}.","Я добавил новый модуль в проект {}.","Центр","Сборки"),
("AlfaKit","альфа кит","Найди библиотеку {}.","В проекте я установил пакет {}.","Документы","Задачи"),
("Kraken","кракен","Нужно проверить приложение {}.","Я поменял настройки сервера {}.","Главная","Панель"),
("Sprint","спринт","Клиент заказал сервис {}.","На сайте {} обновились тарифы.","Тарифы","Информация"),
("Pixel","пиксель","Покажи модель телефона {}.","У телефона {} хорошая камера.","Камера","Магазин"),
("Opera","опера","Попробуй открыть браузер {}.","Как сохранить пароль в браузере {}?","Обновления","Меню"),
("Atlas","атлас","Запусти приложение {}.","Я загрузил справочник в систему {}.","Вход","Справка"),
("Proton","протон","Защищённая почта называется {}.","Я отправлю тебе письмо через сервис {}.","Ключи","Письма"),
("Vektor","вектор","Обнови программу {}.","Удали плагин {} из редактора.","Меню","Модули"),
("Tilda","тильда","Мы собрали страницу в {}.","Для сайта я использовал конструктор {}.","Проект","Дизайн"),
("Inkscape","инкскейп","Открой мой логотип в {}.","Для рисования я скачал редактор {}.","Документ","Файлы"),
("Miro","миро","Давай обсудим проект в {}.","У нас появилась новая доска в {}.","Главная","Доски"),
("Qubit","кубит","Найди сайт компании {}.","Мы запустили сервис {} на ноутбуке.","Вход","Заявки"),
("Vela","вела","Открой страницу сервиса {}.","Обнови браузер {} до последней версии.","Окно","Запуск"),
("Delta","дельта","Установи на телефон приложение {}.","Проверь, как работает сервис {}.","Почта","Облако"),
)
NEGATIVE=(
("Claude","Клод","Картина, которую написал Клод Моне, стоит дорого."),
("Grok","игрок","Этот игрок забил три гола."),
("Opera","опера","Мне нравится итальянская опера."),
("Atlas","атлас","Раскрой школьный атлас на пятой странице."),
("Proton","протон","В центре атома водорода находится протон."),
("Vektor","вектор","Перенеси вектор в начало координат."),
("Pixel","пиксель","На экране погас один пиксель."),
("Sprint","спринт","Я бегаю только спринт."),
("Delta","дельта","Это дельта большой реки."),
("Vela","вела","Она вела автомобиль очень аккуратно."),
("Miro","мира","Это карта мира."),
("Kraken","кракен","В море по легенде обитал кракен."),
)
def build():
    manifest, queue = [], []

    def add(group, ix, text, name, heard, heading, voice):
        clip = f"{group}-{ix + 1:02d}"
        manifest.append(dict(id=clip, text=text, name=name, heard=heard,
                             heading=heading, group=group))
        spoken = text.replace(name, heard) if name else text
        assert not any(c.isascii() and c.isalnum() for c in spoken)
        queue.append(dict(id=clip, voice=VOICES[voice % 2], spoken=spoken))

    for role, group in enumerate(GROUPS):
        for i, (name, heard, first, second, title1, title2) in enumerate(CASES):
            text = (first, second)[role].format(name)
            add(group, i, text, name, heard, (title1, title2)[role] + " — " + name, i + role)
    for i, (foil, heard, text) in enumerate(NEGATIVE):
        assert foil in [x[0] for x in CASES] and heard in text
        add("negative", i, text, "", heard, "Обзор — " + foil, i)
    assert len(set(m["text"] for m in manifest)) == len({m["id"] for m in manifest}) == len(queue)
    return manifest, queue


def pcm(path):
    with wave.open(str(path)) as f:
        assert f.getsampwidth() == 2 and f.getnchannels() == 1
        if f.getframerate() == 16000:
            data = f.readframes(f.getnframes())
        else:
            data = subprocess.run(["ffmpeg", "-nostdin", "-loglevel", "error", "-i", str(path),
                                   "-ac", "1", "-ar", "16000", "-f", "s16le", "pipe:1"],
                                  stdout=subprocess.PIPE, check=True).stdout
    assert len(data) % 2 == 0 and 16000 < len(data) < 12 * 32000 and any(data)
    return data


def generate(ROOT):
    manifest, queue = build()
    with tempfile.TemporaryDirectory(dir=ROOT) as folder:
        job = pathlib.Path(folder)
        (job / "queue.json").write_text(json.dumps(queue), encoding="utf-8")
        subprocess.run(["powershell.exe", "-NoProfile", "-NonInteractive", "-File",
                        str(HERE / "render.ps1"), "-JobDir", str(job)], check=True)
        output = bytearray()
        totals = dict.fromkeys((*GROUPS, "negative"), 0.0)
        for row in manifest:
            data = pcm(job / (row["id"] + ".wav"))
            output.extend(struct.pack("<I", len(data)))
            output.extend(data)
            totals[row["group"]] += len(data) / 32000
        (job / "clips.bin").write_bytes(output)
        (job / "clips.json").write_text(json.dumps(manifest, ensure_ascii=False, indent=2), encoding="utf-8")
        for item in ("clips.bin", "clips.json"):
            (job / item).replace(ROOT / item)
        print(len(queue), "clips,", totals, "seconds")
        print("SHA256", hashlib.sha256(output).hexdigest())



def run(folder,model,rows):
    import re
    def recognize(tag,profiles):
        cfg=folder/(tag+'.json')
        tsv=folder/(tag+'.tsv')
        cfg.write_text(json.dumps(profiles),encoding="utf-8")
        project=HERE.parent.parent
        subprocess.run([project/"target/release/quality.exe",folder/"clips.bin",tsv,"file",model,cfg],check=True,cwd=project)
        return [r.split(chr(9),1)[1] for r in tsv.read_text(encoding="utf-8-sig").splitlines()]
    plain=recognize("plain",[{}]*len(rows))
    normalize=lambda v:re.sub(r'[.!?,]','',v)
    corrections=[dict(name=x["name"],from_=normalize(t),to=normalize(x["text"])) for x,t in zip(rows,plain) if x["group"]=="train"]
    for r in corrections:r["from"]=r.pop("from_")
    learned=json.loads(subprocess.check_output(["node",HERE/"edits.cjs"],input=json.dumps(corrections).encode()))
    print(model,"accepted edits",len(learned))
    for title,memory,tag in [(False,False,"plain"),(True,False,"heading"),(False,True,"memory"),(True,True,"both")]:
        texts=plain if tag=="plain" else recognize(tag,[
            dict(windowTitle=title,heading=row["heading"] if title else "",learned=learned if memory else [])
            if row["group"]!="train" else {} for row in rows])
        hits=false=0
        assert len(texts)==len(rows)
        for row,txt in zip(rows,texts):
            if row["group"]=="test":hits+=row["name"] in re.findall("[a-zA-Z0-9]+",txt)
            elif row["group"]=="negative":false+=row["heading"].split(" — ")[-1].lower() in re.findall("[а-яa-z0-9]+",txt.lower().replace("ё","е"))
        print(model,tag,"exact spelling",hits,"/",len(CASES),"false matches",false,"/",len(NEGATIVE))

if __name__=="__main__":
    with tempfile.TemporaryDirectory() as dest:
        folder=pathlib.Path(dest)
        generate(folder)
        rows=json.loads((folder/"clips.json").read_text(encoding="utf-8"))
        for model in ["giga","tiny"]:run(folder,model,rows)
