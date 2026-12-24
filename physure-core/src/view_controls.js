// Heights are normalized for rendering. Report physical z in the cut control.
const tools = document.createElement('details');
tools.id = 'view-tools';
tools.style.cssText = 'position:absolute;left:10px;bottom:10px;z-index:5;padding:9px 13px;background:#102039ed;color:white;border:1px solid #55728d;border-radius:7px;font:13px/1.8 system-ui;max-width:94%';
tools.innerHTML = '<summary style="cursor:pointer">Surface settings</summary>'+
    '<label>Projection <select><option>Perspective</option><option>Orthographic</option></select></label><br>'+
    '<label>Light <input type="range" min="0" max="1.5" step=".05" value=".75"></label><br>'+
    '<label><input type="checkbox" checked> Mesh lines</label><br>'+
    '<label>Cut at Z <input type="range" min="0" max="1000" value="1000"></label> <output></output>';
document.body.append(tools);
const [light, lines, cut] = tools.querySelectorAll('input');
light.oninput = () => dirLight1.intensity = +light.value;
lines.onchange = () => wireframe.visible = lines.checked;
const perspective = camera;
const ortho = new THREE.OrthographicCamera(-1,1,1,-1,.1,1000);
function fitProjection(w,h) {
    const aspect=w/(h||1);
    const half=maxDim*1.05;
    ortho.left=-half*aspect; ortho.right=half*aspect;
    ortho.top=half; ortho.bottom=-half;
    ortho.updateProjectionMatrix();
}
tools.querySelector('select').onchange = event => {
    const old = camera;
    camera = event.target.selectedIndex ? ortho : perspective;
    camera.position.copy(old.position);
    camera.quaternion.copy(old.quaternion);
    controls.object = camera;
    updateSize();
    controls.update();
};
const plane = new THREE.Plane(new THREE.Vector3(0,-1,0),bbox.max.y);
const trace = new THREE.LineSegments(new THREE.BufferGeometry(),new THREE.LineBasicMaterial({color:0xffb444,depthTest:false}));
trace.renderOrder=5;
scene.add(trace);
function updateCut(){
    const ratio=+cut.value/1000;
    const level=bbox.min.y+ratio*size.y;
    plane.constant=level;
    const planes=ratio===1?[]:[plane];
    renderer.localClippingEnabled=!!planes.length;
    material.clippingPlanes=wireframeMat.clippingPlanes=planes;
    tools.querySelector('output').textContent=planes.length?Number((zMin+ratio*(zMax-zMin)).toPrecision(5)):'Off';
    tooltip.style.display='none';
    const positions=[];
    if(planes.length)for(let i=0;i<indices.length;i+=3){
        for(let j=0;j<3;j++){
            const a=3*indices[i+j], b=3*indices[i+(j+1)%3];
            if((vertices[a+1]>level)===(vertices[b+1]>level))continue;
            const t=(level-vertices[a+1])/(vertices[b+1]-vertices[a+1]);
            positions.push(vertices[a]+t*(vertices[b]-vertices[a]),level,vertices[a+2]+t*(vertices[b+2]-vertices[a+2]));
        }
    }
    trace.geometry.dispose();
    trace.geometry=new THREE.BufferGeometry();
    trace.geometry.setAttribute('position',new THREE.Float32BufferAttribute(positions,3));
    trace.visible=positions.length>0;
}
cut.oninput=updateCut;
updateCut();
