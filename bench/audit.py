from zipfile import ZipFile
from xml.etree import ElementTree as ET
for k in 'ef':
    with ZipFile('.work/'+k+'.xlsx') as src,ZipFile('.work/edited-'+k+'.xlsx') as dst:
        assert dst.testzip() is None
        lost=set(src.namelist())-set(dst.namelist())
        changed=sorted(i for i in src.namelist() if i not in lost and src.read(i)!=dst.read(i))
        sheet=ET.fromstring(dst.read('xl/worksheets/sheet1.xml'))
        assert float(sheet.findtext('.//{*}c[@r="B3"]/{*}v'))==42
        print(k,'B3=42','lost',sorted(lost),'changed',changed)
        if k=='e':
            for t in ['pane','autoFilter','cfRule','dataValidation']:
                print(t,sheet.find('.//{*}'+t).attrib)
        else:
            for folder in ('xl/charts/','xl/pivotTables/','xl/pivotCache/','xl/media/'):
                assert any(n.startswith(folder) for n in dst.namelist())
