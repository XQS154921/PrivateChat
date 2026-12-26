import "./home-scene.css";

export function HomeScene(){
  return <div className="home-scene" aria-hidden="true">
    <div className="scene-glow"/>
    <div className="scene-art"/>
    <div className="scene-snow"/>
    <svg className="scene-boat" viewBox="0 0 100 108">
      <path d="M51 4V89" stroke="#8c644b" strokeWidth="2"/>
      <path d="M48 12Q16 56 10 78L48 74" fill="#fff9e9"/>
      <path d="M55 26Q81 50 90 77L55 74" fill="#ffd5a2"/>
      <path d="M51 3L32 9 51 14" fill="#ff916a"/>
      <path d="M4 81Q55 90 97 80L80 95H18Z" fill="#f6a678"/>
      <path d="M9 87Q55 95 91 86L80 96H18Z" fill="#113256"/>
      <path d="M2 97Q15 92 29 97T61 97T99 97" stroke="#c6fffc" strokeWidth="3" fill="none"/>
    </svg>
    <div className="scene-ripples"/>
  </div>;
}