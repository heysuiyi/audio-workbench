type VinylRecordProps = { playing?: boolean };

function VinylRecord({ playing = false }: VinylRecordProps) {
  return (
    <div className={`turntable${playing ? " is-playing" : ""}`} aria-hidden="true">
      <div className="turntable-plinth">
        <div className="vinyl-disc">
          <div className="vinyl-label"><span>AUDIO</span><strong>声 音</strong><span>WORKBENCH · 33⅓</span></div>
        </div>
        <div className="turntable-arm"><span /></div>
        <div className="turntable-light" />
        <span className="turntable-caption">AUDIO WORKBENCH</span>
      </div>
    </div>
  );
}

export default VinylRecord;
