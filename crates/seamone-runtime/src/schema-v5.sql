UPDATE recordings SET info=json_set(info,'$.language','ko')
    WHERE transcription_state='complete';
INSERT INTO settings(key,value) SELECT 'language','ko'
    WHERE EXISTS (SELECT 1 FROM recordings)
    AND NOT EXISTS (SELECT 1 FROM settings WHERE key='language');
PRAGMA user_version = 5;
