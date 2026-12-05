#!/usr/bin/env bash
set -euo pipefail
ROOT=/tmp/jf1947
B=http://127.0.0.1:18096
mkdir -p $ROOT/media/movies $ROOT/media/shows $ROOT/config $ROOT/cache
cd $ROOT/media
mk() { ffmpeg -loglevel error -y -f lavfi -i testsrc=size=320x180:rate=10:duration=4 -f lavfi -i sine=frequency=440:duration=4 -c:v libx264 -pix_fmt yuv420p -c:a aac -shortest "$1"; }
movie() { d="movies/$1"; mkdir -p "$d"; mk "$d/$1.mp4"; printf '<movie><title>%s</title><plot>%s</plot>%s</movie>' "$2" "$3" "$4" > "$d/$1.nfo"; }
LONG="The Extraordinarily Long and Winding Chronicle of a Lighthouse Keepers Daughter Who Crossed Seven Seas Looking for a Lost Orchestra"
OV=$(python3 -c "print(('The keeper climbs the stairs again and finds the lamp already burning, though nobody has been up there since the autumn storm. '*30)[:2000])")
movie long "$LONG" "$OV" "<year>2019</year><mpaa>TV-MA</mpaa><genre>Science Fiction</genre><genre>Adventure</genre><genre>Drama</genre>"
movie nospace "Supercalifragilisticexpialidocious_Unbroken_Title_Without_Any_Spaces_At_All_1234567890" "Short." ""
movie cjk "千と千尋の神隠し 長いタイトルのテスト映画 夜明けの港と灯台守" "十歳の少女が両親と引っ越す途中、不思議な世界に迷い込む。名前を奪われた少女は、湯屋で働きながら元の世界に戻る方法を探す。" "<year>2001</year>"
movie arabic "الرجل الذي باع العالم والرحلة الطويلة" "قصة طويلة عن حارس منارة." "<year>2010</year>"
movie thai "ต้มยำกุ้งและการเดินทางอันแสนยาวไกล" "เรื่องราวยาว" "<year>2010</year>"
movie accent "Amélie à Zürich: Crème Brûlée, Ñandú et l'Œuvre Naïve" "Une histoire naïve à Zürich." "<year>2004</year>"
movie bare "No artwork, no year" "" ""
movie testpattern "Test Pattern (2020)" "A test." "<year>2020</year>"
mv "movies/testpattern/testpattern.mp4" "movies/testpattern/Test Pattern (2020).mp4"
mv "movies/testpattern/testpattern.nfo" "movies/testpattern/Test Pattern (2020).nfo"
mkdir -p "shows/Thirty Seasons of Harbour Lights" "shows/Color Bars/Season 01"
mk /tmp/jf1947/base.mp4
cp base.mp4 "shows/Color Bars/Season 01/Color Bars S01E01.mp4" 2>/dev/null || cp /tmp/jf1947/base.mp4 "shows/Color Bars/Season 01/Color Bars S01E01.mp4"
cp /tmp/jf1947/base.mp4 "shows/Color Bars/Season 01/Color Bars S01E02.mp4"
cd "shows/Thirty Seasons of Harbour Lights"
printf '<tvshow><title>Thirty Seasons of Harbour Lights</title><plot>%s</plot><year>1994</year></tvshow>' "$OV" > tvshow.nfo
for s in $(seq 1 30); do
  d=$(printf "Season %02d" $s); mkdir -p "$d"; n=3; [ $s = 1 ] && n=100
  for e in $(seq 1 $n); do
    f=$(printf "Harbour Lights S%02dE%02d" $s $e); cp /tmp/jf1947/base.mp4 "$d/$f.mp4"
    t="Episode $e"; [ $((e % 7)) = 1 ] && t="Episode with a very long name that goes on and on about the keeper, the boat and the storm that came in from the north"
    printf '<episodedetails><title>%s</title><season>%s</season><episode>%s</episode></episodedetails>' "$t" $s $e > "$d/$f.nfo"
  done
done
docker run -d --name tvbench-1947-jf -p 127.0.0.1:18096:8096 -v $ROOT/media:/media:ro -v $ROOT/config:/config -v $ROOT/cache:/cache jellyfin/jellyfin > /dev/null
for i in $(seq 1 90); do
  c=$(curl -s -o /dev/null -w '%{http_code}' $B/System/Info/Public || true)
  [ "$c" = 200 ] && break
  sleep 2
done
H='Authorization: MediaBrowser Client="t", Device="d", DeviceId="x", Version="1"'
J='Content-Type: application/json'
curl -s -o /dev/null -X POST -H "$H" -H "$J" -d '{"UiCulture":"en-US","MetadataCountryCode":"US","PreferredMetadataLanguage":"en"}' $B/Startup/Configuration
curl -s -o /dev/null -H "$H" $B/Startup/User
curl -s -o /dev/null -X POST -H "$H" -H "$J" -d '{"Name":"tester","Password":"testerpw"}' $B/Startup/User
curl -s -o /dev/null -X POST -H "$H" -H "$J" -d '{}' $B/Startup/Complete
T=$(curl -s -X POST -H "$H" -H "$J" -d '{"Username":"tester","Pw":"testerpw"}' $B/Users/AuthenticateByName | grep -o '"AccessToken":"[^"]*' | cut -d'"' -f4)
A="Authorization: MediaBrowser Client=\"t\", Device=\"d\", DeviceId=\"x\", Version=\"1\", Token=\"$T\""
curl -s -o /dev/null -X POST -H "$A" -H "$J" -d '{"LibraryOptions":{"PathInfos":[{"Path":"/media/movies"}],"EnableRealtimeMonitor":false}}' "$B/Library/VirtualFolders?name=Movies&collectionType=movies&refreshLibrary=true"
curl -s -o /dev/null -X POST -H "$A" -H "$J" -d '{"LibraryOptions":{"PathInfos":[{"Path":"/media/shows"}],"EnableRealtimeMonitor":false}}' "$B/Library/VirtualFolders?name=Shows&collectionType=tvshows&refreshLibrary=true"
for i in $(seq 1 60); do
  n=$(curl -s -H "$A" "$B/Items?Recursive=true&IncludeItemTypes=Episode,Movie&Limit=1" | grep -o '"TotalRecordCount":[0-9]*' | cut -d: -f2)
  [ "${n:-0}" -ge 196 ] && break
  sleep 3
done
echo "items $n"
echo "$T" > $ROOT/token
curl -s -H "$A" $B/System/Configuration | grep -o '"EnableQuickConnect[^,]*\|QuickConnect[^,]*' | head -n 3
curl -s -H "$A" $B/QuickConnect/Enabled
