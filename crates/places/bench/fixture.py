from pathlib import Path
import json, sys
places=[('București','Bucharest',26.1025,44.4268,'ro'),('Cluj-Napoca','Cluj-Napoca',23.59,46.77,'ro'),('Brașov','Brasov',25.59,45.65,'ro'),('München','Munich',11.58,48.14,'de'),('Köln','Cologne',6.96,50.94,'de'),('London','London',-0.1276,51.5072,'gb'),('Paris','Paris',2.3522,48.8566,'fr'),('Wien','Vienna',16.3738,48.2082,'at'),('Iași','Iasi',27.58,47.16,'ro'),('Praha','Prague',14.42,50.08,'cz')]
with Path(sys.argv[1]).open('x', encoding='utf-8') as f:
 def emit(k,v):print(json.dumps(dict(type=k,content=v),ensure_ascii=False),file=f)
 emit('NominatimDumpFile',dict(version='0.1.0',generator='songbird-test',database_version='5.1.0-0',features={'sorted_by_country':False,'has_addresslines':True},data_timestamp='2026-01-06T15:53:42+00:00'))
 for i,(name,en,x,y,cc) in enumerate(places,1):
  emit('Place',dict(place_id=i,object_type='N',object_id=i,categories=['osm.place.city'],rank_address=16,rank_search=16,importance=0.8,name={'name':name,'name:en':en},country_code=cc,centroid=[x,y],geometry={'type':'Point','coordinates':[x,y]}))
 for i in range(int(sys.argv[2]) if len(sys.argv)>2 else 5000):
  x=24.0+(i%100)*.001
  y=46.0+(i//100%10000)*.001
  emit('Place',dict(place_id=1000+i,object_type='N',object_id=1000+i,categories=['osm.amenity.cafe'],rank_address=30,rank_search=30,importance=0.01+(i%73)*.0001,name={'name':f'Cafe Test {i}'},country_code='ro',centroid=[x,y],geometry={'type':'Point','coordinates':[x,y]}))
